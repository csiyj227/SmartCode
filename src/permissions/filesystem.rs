//! 文件系统权限
//!
//! 验证文件路径的读写权限，包括路径敏感度分类、
//! 项目边界检测和符号链接安全检查。

use std::path::{Path, PathBuf};

/// Path sensitivity classification
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum PathSensitivity {
    /// Public paths: temp dirs, build output, etc.
    Public,
    /// Internal paths: project source code, configs
    Internal,
    /// Sensitive paths: credentials, keys, secrets
    Sensitive,
    /// Critical paths: system files, boot, kernel
    Critical,
}

/// 文件系统权限检查器
pub struct FilesystemPermissions {
    /// 允许写入的路径列表
    writable_roots: Vec<PathBuf>,
    /// 明确禁止的路径
    denied_paths: Vec<PathBuf>,
    /// 工作目录 (project root)
    cwd: PathBuf,
}

impl FilesystemPermissions {
    /// 创建新的权限检查器
    pub fn new(cwd: &Path) -> Self {
        let writable_roots = vec![
            cwd.canonicalize().unwrap_or_else(|_| cwd.to_path_buf()),
            std::env::temp_dir().canonicalize().unwrap_or_else(|_| std::env::temp_dir()),
        ];

        let denied_paths = vec![
            PathBuf::from("/etc/passwd"),
            PathBuf::from("/etc/shadow"),
            PathBuf::from("/dev"),
            PathBuf::from("/proc"),
            PathBuf::from("/sys"),
        ];

        let canonical_cwd = cwd.canonicalize().unwrap_or_else(|_| cwd.to_path_buf());
        Self { writable_roots, denied_paths, cwd: canonical_cwd }
    }

    /// Check if a path is within the project directory
    pub fn is_within_project(&self, path: &Path) -> bool {
        let resolved = self.resolve_path(path);
        resolved.starts_with(&self.cwd)
    }

    /// Check if a path is safe for writing
    ///
    /// A path is safe to write if:
    /// - It is within a writable root
    /// - It is not in the denied list
    /// - It is not classified as sensitive or critical
    /// - It does not escape project boundaries via symlink (when resolvable)
    pub fn is_safe_write_path(&self, path: &Path) -> bool {
        let resolved = self.resolve_path(path);

        // Check denied list
        if self.is_denied(&resolved) {
            return false;
        }

        // Check sensitivity -- sensitive/critical paths are not safe to write
        let sensitivity = Self::classify_path_sensitivity(&resolved);
        if matches!(sensitivity, PathSensitivity::Sensitive | PathSensitivity::Critical) {
            return false;
        }

        // Must be within a writable root
        if !self.writable_roots.iter().any(|root| resolved.starts_with(root)) {
            return false;
        }

        // If the path exists and is a symlink, resolve and check the target
        if resolved.exists() && Self::is_symlink(&resolved) {
            if let Ok(real) = std::fs::canonicalize(&resolved) {
                // The symlink target must also be within a writable root
                return self.writable_roots.iter().any(|root| real.starts_with(root));
            }
            // Cannot resolve symlink -- not safe
            return false;
        }

        true
    }

    /// Classify the sensitivity level of a path
    pub fn classify_path_sensitivity(path: &Path) -> PathSensitivity {
        let path_str = path.to_string_lossy();

        // Critical system paths
        static CRITICAL_PREFIXES: &[&str] = &[
            "/boot", "/dev", "/proc", "/sys",
            "/etc/shadow", "/etc/sudoers",
        ];
        for prefix in CRITICAL_PREFIXES {
            if path_str.starts_with(prefix) {
                return PathSensitivity::Critical;
            }
        }

        // Sensitive paths (credentials, keys, secrets)
        static SENSITIVE_PATTERNS: &[&str] = &[
            ".env", ".pem", ".key", ".p12", ".pfx",
            "id_rsa", "id_ed25519", "id_ecdsa",
            "credentials", "secrets", ".htpasswd",
            "/etc/passwd", "/etc/hosts",
            ".ssh/", ".gnupg/", ".aws/credentials",
        ];
        for pattern in SENSITIVE_PATTERNS {
            if path_str.contains(pattern) {
                return PathSensitivity::Sensitive;
            }
        }

        // Internal project paths
        static INTERNAL_INDICATORS: &[&str] = &[
            "src/", "lib/", "app/", "internal/",
            "Cargo.toml", "package.json", "go.mod",
            ".git/", ".gitignore", "Makefile",
        ];
        for indicator in INTERNAL_INDICATORS {
            if path_str.contains(indicator) {
                return PathSensitivity::Internal;
            }
        }

        // Public paths (temp, build output, logs)
        static PUBLIC_INDICATORS: &[&str] = &[
            "/tmp/", "target/", "dist/", "build/",
            "node_modules/", "__pycache__/", ".cache/",
            "log/", "logs/",
        ];
        for indicator in PUBLIC_INDICATORS {
            if path_str.contains(indicator) {
                return PathSensitivity::Public;
            }
        }

        // Default to Internal for paths within a project
        PathSensitivity::Internal
    }

    /// Resolve a symlink and check if the target escapes project boundaries
    ///
    /// Returns `Ok(real_path)` if the symlink resolves to a path within
    /// a writable root. Returns `Err(reason)` if it escapes or cannot be resolved.
    pub fn check_symlink_safety(&self, path: &Path) -> Result<PathBuf, String> {
        let resolved = self.resolve_path(path);

        if !Self::is_symlink(&resolved) {
            return Ok(resolved);
        }

        match std::fs::canonicalize(&resolved) {
            Ok(real) => {
                if self.writable_roots.iter().any(|root| real.starts_with(root)) {
                    Ok(real)
                } else {
                    Err(format!(
                        "Symlink {} resolves to {} which is outside writable roots",
                        resolved.display(),
                        real.display()
                    ))
                }
            }
            Err(e) => Err(format!(
                "Cannot resolve symlink {}: {}",
                resolved.display(),
                e
            )),
        }
    }

    /// 检查路径是否可写
    pub fn is_writable(&self, path: &Path) -> bool {
        let path = self.resolve_path(path);

        // 检查是否在禁止列表
        if self.is_denied(&path) {
            return false;
        }

        // 检查是否在可写根目录下
        self.writable_roots.iter().any(|root| path.starts_with(root))
    }

    /// 检查路径是否可读
    pub fn is_readable(&self, path: &Path) -> bool {
        let path = self.resolve_path(path);
        !self.is_denied(&path)
    }

    /// 检查路径是否被禁止
    pub fn is_denied(&self, path: &Path) -> bool {
        self.denied_paths.iter().any(|denied| path.starts_with(denied))
    }

    /// 添加可写根
    pub fn add_writable_root(&mut self, path: PathBuf) {
        if !self.writable_roots.contains(&path) {
            self.writable_roots.push(path);
        }
    }

    /// 添加禁止路径
    pub fn add_denied_path(&mut self, path: PathBuf) {
        if !self.denied_paths.contains(&path) {
            self.denied_paths.push(path);
        }
    }

    /// 解析相对路径为绝对路径
    fn resolve_path(&self, path: &Path) -> PathBuf {
        if path.is_absolute() {
            // Try to canonicalize absolute paths to handle symlinks like /tmp -> /private/tmp
            path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
        } else {
            // For relative paths, join with (already canonical) cwd
            self.cwd.join(path)
        }
    }

    /// 检查是否是符号链接（安全检查）
    pub fn is_symlink(path: &Path) -> bool {
        path.symlink_metadata()
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false)
    }

    /// 获取可写根列表
    pub fn writable_roots(&self) -> &[PathBuf] {
        &self.writable_roots
    }

    /// Get the project root directory
    pub fn project_root(&self) -> &Path {
        &self.cwd
    }

    // ════════════════════════════════════════════════════════
    // Writable path allowlist management
    // ════════════════════════════════════════════════════════

    /// Set the entire writable path allowlist, replacing defaults.
    pub fn set_writable_roots(&mut self, roots: Vec<PathBuf>) {
        self.writable_roots = roots;
    }

    /// Remove a writable root. Returns true if it was present.
    pub fn remove_writable_root(&mut self, path: &Path) -> bool {
        let before = self.writable_roots.len();
        self.writable_roots.retain(|r| r != path);
        self.writable_roots.len() < before
    }

    /// Check if a specific path is in the writable allowlist.
    pub fn is_in_allowlist(&self, path: &Path) -> bool {
        let resolved = self.resolve_path(path);
        self.writable_roots.iter().any(|root| resolved.starts_with(root))
    }

    // ════════════════════════════════════════════════════════
    // Symlink resolution and validation
    // ════════════════════════════════════════════════════════

    /// Recursively resolve all symlinks in a path, returning the final
    /// canonical path. Returns an error if the chain is too deep (>40 hops)
    /// to guard against symlink loops.
    pub fn resolve_symlink_chain(path: &Path, max_depth: u32) -> Result<PathBuf, String> {
        let mut current = path.to_path_buf();
        for _ in 0..max_depth {
            if !Self::is_symlink(&current) {
                return Ok(current);
            }
            match std::fs::read_link(&current) {
                Ok(target) => {
                    if target.is_relative() {
                        if let Some(parent) = current.parent() {
                            current = parent.join(&target);
                        } else {
                            current = target;
                        }
                    } else {
                        current = target;
                    }
                }
                Err(e) => return Err(format!("Cannot read symlink {}: {}", current.display(), e)),
            }
        }
        Err(format!(
            "Symlink chain too deep (>{} hops) starting at {}",
            max_depth,
            path.display()
        ))
    }

    /// Validate that a symlink target stays within the project boundary.
    /// Returns the resolved target path on success, or an error description.
    pub fn validate_symlink_target(&self, symlink_path: &Path) -> Result<PathBuf, String> {
        let resolved = self.resolve_path(symlink_path);
        if !Self::is_symlink(&resolved) {
            return Ok(resolved);
        }
        let target = Self::resolve_symlink_chain(&resolved, 40)?;
        if target.starts_with(&self.cwd) {
            Ok(target)
        } else if self.writable_roots.iter().any(|r| target.starts_with(r)) {
            Ok(target)
        } else {
            Err(format!(
                "Symlink {} resolves to {} outside project boundary",
                symlink_path.display(),
                target.display()
            ))
        }
    }

    // ════════════════════════════════════════════════════════
    // Path canonicalization
    // ════════════════════════════════════════════════════════

    /// Canonicalize a path, resolving `.`, `..`, and symlinks.
    /// Falls back to the logical resolution (without filesystem access)
    /// if the path does not exist.
    pub fn canonicalize(&self, path: &Path) -> PathBuf {
        let absolute = self.resolve_path(path);
        // Try real filesystem canonicalization first
        if let Ok(canon) = std::fs::canonicalize(&absolute) {
            return canon;
        }
        // Fallback: logical normalization
        Self::normalize_path(&absolute)
    }

    /// Normalize a path by resolving `.` and `..` components without
    /// touching the filesystem.
    pub fn normalize_path(path: &Path) -> PathBuf {
        let mut components = Vec::new();
        for component in path.components() {
            match component {
                std::path::Component::CurDir => {} // skip `.`
                std::path::Component::ParentDir => {
                    // pop if we can, unless we would pop past root
                    if let Some(last) = components.last() {
                        if !matches!(last, std::path::Component::RootDir) {
                            components.pop();
                            continue;
                        }
                    }
                    components.push(component);
                }
                _ => components.push(component),
            }
        }
        components.iter().collect()
    }

    // ════════════════════════════════════════════════════════
    // Temporary directory detection
    // ════════════════════════════════════════════════════════

    /// Check whether a path resides in a temporary directory.
    pub fn is_temp_path(path: &Path) -> bool {
        let path_str = path.to_string_lossy();
        let temp_dir = std::env::temp_dir();
        let temp_str = temp_dir.to_string_lossy();

        // Check standard temp directories
        path_str.starts_with("/tmp")
            || path_str.starts_with("/var/tmp")
            || path_str.starts_with(&*temp_str)
            || path_str.contains("/Caches/")
            || path_str.starts_with("/var/folders/")  // macOS temp
    }

    /// Check if a path is in a build output / artifact directory.
    pub fn is_build_output_path(path: &Path) -> bool {
        let path_str = path.to_string_lossy();
        static BUILD_DIRS: &[&str] = &[
            "/target/", "/dist/", "/build/", "/out/",
            "/node_modules/", "/__pycache__/", "/.cache/",
            "/.next/", "/.nuxt/", "/.output/",
        ];
        BUILD_DIRS.iter().any(|d| path_str.contains(d))
    }

    // ════════════════════════════════════════════════════════
    // Project boundary enforcement
    // ════════════════════════════════════════════════════════

    /// Strict project boundary check: the path must resolve to within
    /// the project root, even after symlink resolution and normalization.
    pub fn enforce_project_boundary(&self, path: &Path) -> Result<PathBuf, String> {
        let canonical = self.canonicalize(path);
        let canonical_cwd = self.cwd.canonicalize().unwrap_or_else(|_| self.cwd.clone());
        if canonical.starts_with(&canonical_cwd) {
            Ok(canonical)
        } else {
            Err(format!(
                "Path {} (resolved to {}) is outside the project boundary {}",
                path.display(),
                canonical.display(),
                self.cwd.display()
            ))
        }
    }

    /// Check if a path attempts to escape the project root via `..`.
    pub fn has_path_traversal(path: &Path) -> bool {
        path.components().any(|c| matches!(c, std::path::Component::ParentDir))
    }

    /// Validate that a path does not escape the project boundary via
    /// directory traversal. Returns the normalized path on success.
    pub fn check_traversal_escape(&self, path: &Path) -> Result<PathBuf, String> {
        let resolved = self.resolve_path(path);
        let normalized = Self::normalize_path(&resolved);
        if normalized.starts_with(&self.cwd) {
            Ok(normalized)
        } else {
            Err(format!(
                "Path traversal detected: {} escapes project root {}",
                path.display(),
                self.cwd.display()
            ))
        }
    }

    // ════════════════════════════════════════════════════════
    // Gitignore-aware filtering
    // ════════════════════════════════════════════════════════

    /// Check if a path matches common gitignore patterns for the project.
    /// This is a lightweight heuristic check, not a full gitignore parser.
    pub fn matches_gitignore_patterns(path: &Path) -> bool {
        let path_str = path.to_string_lossy();

        static IGNORED_PATTERNS: &[&str] = &[
            // Build outputs
            "target/", "dist/", "build/", "out/",
            // Dependencies
            "node_modules/", "vendor/", ".bundle/",
            // Caches
            "__pycache__/", ".cache/", ".pytest_cache/",
            ".mypy_cache/", ".ruff_cache/",
            // IDE / editor
            ".idea/", ".vscode/", "*.swp", "*.swo", "*~",
            // OS files
            ".DS_Store", "Thumbs.db",
            // Compiled files
            "*.pyc", "*.pyo", "*.o", "*.so", "*.dylib",
            // Logs
            "*.log",
        ];

        for pattern in IGNORED_PATTERNS {
            if pattern.starts_with('*') {
                // Suffix match
                let suffix = &pattern[1..];
                if path_str.ends_with(suffix) {
                    return true;
                }
            } else if pattern.ends_with('/') {
                // Directory match
                if path_str.contains(pattern) {
                    return true;
                }
            } else {
                // Exact filename match
                let filename = path.file_name().map(|n| n.to_string_lossy());
                if let Some(name) = filename {
                    if name == *pattern {
                        return true;
                    }
                }
            }
        }

        false
    }

    /// Filter a list of paths, excluding those matching gitignore patterns.
    pub fn filter_gitignored(paths: &[PathBuf]) -> Vec<PathBuf> {
        paths
            .iter()
            .filter(|p| !Self::matches_gitignore_patterns(p))
            .cloned()
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_cwd_is_writable() {
        let tmp = tempfile::TempDir::new().unwrap();
        let perms = FilesystemPermissions::new(tmp.path());
        assert!(perms.is_writable(tmp.path()));
    }

    #[test]
    fn test_temp_dir_is_writable() {
        let tmp = tempfile::TempDir::new().unwrap();
        let perms = FilesystemPermissions::new(tmp.path());
        assert!(perms.is_writable(&std::env::temp_dir()));
    }

    #[test]
    fn test_denied_path_not_writable() {
        let tmp = tempfile::TempDir::new().unwrap();
        let perms = FilesystemPermissions::new(tmp.path());
        assert!(!perms.is_writable(Path::new("/etc/passwd")));
    }

    #[test]
    fn test_denied_path_not_readable() {
        let tmp = tempfile::TempDir::new().unwrap();
        let perms = FilesystemPermissions::new(tmp.path());
        assert!(!perms.is_readable(Path::new("/dev/random")));
    }

    #[test]
    fn test_outside_writable_not_writable() {
        let tmp = tempfile::TempDir::new().unwrap();
        let perms = FilesystemPermissions::new(tmp.path());
        assert!(!perms.is_writable(Path::new("/usr/bin/something")));
    }

    #[test]
    fn test_add_writable_root() {
        let tmp = tempfile::TempDir::new().unwrap();
        let mut perms = FilesystemPermissions::new(tmp.path());
        let extra = PathBuf::from("/opt/custom");
        perms.add_writable_root(extra.clone());
        assert!(perms.writable_roots().contains(&extra));
    }

    #[test]
    fn test_relative_path_resolves() {
        let tmp = tempfile::TempDir::new().unwrap();
        let perms = FilesystemPermissions::new(tmp.path());
        assert!(perms.is_writable(Path::new("src/main.rs")));
    }

    #[test]
    fn test_is_symlink_regular_file() {
        let tmp = tempfile::NamedTempFile::new().unwrap();
        assert!(!FilesystemPermissions::is_symlink(tmp.path()));
    }

    // ── is_within_project tests ──

    #[test]
    fn test_within_project_relative() {
        let tmp = tempfile::TempDir::new().unwrap();
        let perms = FilesystemPermissions::new(tmp.path());
        assert!(perms.is_within_project(Path::new("src/main.rs")));
    }

    #[test]
    fn test_within_project_absolute_inside() {
        let tmp = tempfile::TempDir::new().unwrap();
        let canonical = tmp.path().canonicalize().unwrap();
        let perms = FilesystemPermissions::new(tmp.path());
        let inside = canonical.join("subdir/file.txt");
        assert!(perms.is_within_project(&inside));
    }

    #[test]
    fn test_not_within_project() {
        let tmp = tempfile::TempDir::new().unwrap();
        let perms = FilesystemPermissions::new(tmp.path());
        assert!(!perms.is_within_project(Path::new("/usr/bin/ls")));
    }

    // ── is_safe_write_path tests ──

    #[test]
    fn test_safe_write_path_in_project() {
        let tmp = tempfile::TempDir::new().unwrap();
        let perms = FilesystemPermissions::new(tmp.path());
        assert!(perms.is_safe_write_path(Path::new("output.txt")));
    }

    #[test]
    fn test_unsafe_write_path_denied() {
        let tmp = tempfile::TempDir::new().unwrap();
        let perms = FilesystemPermissions::new(tmp.path());
        assert!(!perms.is_safe_write_path(Path::new("/etc/passwd")));
    }

    #[test]
    fn test_unsafe_write_path_sensitive() {
        let tmp = tempfile::TempDir::new().unwrap();
        let perms = FilesystemPermissions::new(tmp.path());
        // Even within project, .env files are sensitive
        let env_path = tmp.path().join(".env");
        assert!(!perms.is_safe_write_path(&env_path));
    }

    #[test]
    fn test_unsafe_write_path_outside_roots() {
        let tmp = tempfile::TempDir::new().unwrap();
        let perms = FilesystemPermissions::new(tmp.path());
        assert!(!perms.is_safe_write_path(Path::new("/opt/random/file")));
    }

    // ── classify_path_sensitivity tests ──

    #[test]
    fn test_sensitivity_critical() {
        assert_eq!(
            FilesystemPermissions::classify_path_sensitivity(Path::new("/boot/vmlinuz")),
            PathSensitivity::Critical
        );
        assert_eq!(
            FilesystemPermissions::classify_path_sensitivity(Path::new("/dev/sda")),
            PathSensitivity::Critical
        );
        assert_eq!(
            FilesystemPermissions::classify_path_sensitivity(Path::new("/proc/1/status")),
            PathSensitivity::Critical
        );
    }

    #[test]
    fn test_sensitivity_sensitive() {
        assert_eq!(
            FilesystemPermissions::classify_path_sensitivity(Path::new("/home/user/.env")),
            PathSensitivity::Sensitive
        );
        assert_eq!(
            FilesystemPermissions::classify_path_sensitivity(Path::new("/home/user/.ssh/id_rsa")),
            PathSensitivity::Sensitive
        );
        assert_eq!(
            FilesystemPermissions::classify_path_sensitivity(Path::new("/project/credentials.json")),
            PathSensitivity::Sensitive
        );
    }

    #[test]
    fn test_sensitivity_internal() {
        assert_eq!(
            FilesystemPermissions::classify_path_sensitivity(Path::new("/project/src/main.rs")),
            PathSensitivity::Internal
        );
        assert_eq!(
            FilesystemPermissions::classify_path_sensitivity(Path::new("/project/Cargo.toml")),
            PathSensitivity::Internal
        );
    }

    #[test]
    fn test_sensitivity_public() {
        assert_eq!(
            FilesystemPermissions::classify_path_sensitivity(Path::new("/tmp/build_output")),
            PathSensitivity::Public
        );
        assert_eq!(
            FilesystemPermissions::classify_path_sensitivity(Path::new("/project/target/debug/app")),
            PathSensitivity::Public
        );
    }

    #[test]
    fn test_sensitivity_ordering() {
        assert!(PathSensitivity::Critical > PathSensitivity::Sensitive);
        assert!(PathSensitivity::Sensitive > PathSensitivity::Internal);
        assert!(PathSensitivity::Internal > PathSensitivity::Public);
    }

    // ── check_symlink_safety tests ──

    #[test]
    fn test_symlink_safety_regular_file() {
        let tmp = tempfile::TempDir::new().unwrap();
        let file_path = tmp.path().join("regular.txt");
        std::fs::write(&file_path, "test").unwrap();
        let perms = FilesystemPermissions::new(tmp.path());
        assert!(perms.check_symlink_safety(&file_path).is_ok());
    }

    #[test]
    fn test_symlink_safety_nonexistent() {
        let tmp = tempfile::TempDir::new().unwrap();
        let perms = FilesystemPermissions::new(tmp.path());
        // Non-existent path is not a symlink, so it passes
        let result = perms.check_symlink_safety(&tmp.path().join("nope.txt"));
        assert!(result.is_ok());
    }

    // ── project_root test ──

    #[test]
    fn test_project_root() {
        let tmp = tempfile::TempDir::new().unwrap();
        let canonical = tmp.path().canonicalize().unwrap();
        let perms = FilesystemPermissions::new(tmp.path());
        assert_eq!(perms.project_root(), canonical.as_path());
    }

    // ════════════════════════════════════════════════════════
    // Writable path allowlist tests
    // ════════════════════════════════════════════════════════

    #[test]
    fn test_set_writable_roots() {
        let tmp = tempfile::TempDir::new().unwrap();
        let mut perms = FilesystemPermissions::new(tmp.path());
        let custom = vec![PathBuf::from("/custom/root")];
        perms.set_writable_roots(custom.clone());
        assert_eq!(perms.writable_roots(), &custom);
    }

    #[test]
    fn test_remove_writable_root() {
        let tmp = tempfile::TempDir::new().unwrap();
        let mut perms = FilesystemPermissions::new(tmp.path());
        let extra = PathBuf::from("/opt/extra");
        perms.add_writable_root(extra.clone());
        assert!(perms.remove_writable_root(&extra));
        assert!(!perms.writable_roots().contains(&extra));
    }

    #[test]
    fn test_remove_writable_root_nonexistent() {
        let tmp = tempfile::TempDir::new().unwrap();
        let mut perms = FilesystemPermissions::new(tmp.path());
        assert!(!perms.remove_writable_root(Path::new("/does/not/exist")));
    }

    #[test]
    fn test_is_in_allowlist() {
        let tmp = tempfile::TempDir::new().unwrap();
        let canonical = tmp.path().canonicalize().unwrap();
        let perms = FilesystemPermissions::new(tmp.path());
        let inside = canonical.join("src/main.rs");
        assert!(perms.is_in_allowlist(&inside));
        assert!(!perms.is_in_allowlist(Path::new("/usr/bin/ls")));
    }

    #[test]
    fn test_is_in_allowlist_relative() {
        let tmp = tempfile::TempDir::new().unwrap();
        let perms = FilesystemPermissions::new(tmp.path());
        assert!(perms.is_in_allowlist(Path::new("src/lib.rs")));
    }

    // ════════════════════════════════════════════════════════
    // Symlink resolution tests
    // ════════════════════════════════════════════════════════

    #[test]
    fn test_resolve_symlink_chain_regular_file() {
        let tmp = tempfile::TempDir::new().unwrap();
        let file = tmp.path().join("regular.txt");
        std::fs::write(&file, "hello").unwrap();
        let result = FilesystemPermissions::resolve_symlink_chain(&file, 40);
        assert!(result.is_ok());
    }

    #[test]
    fn test_resolve_symlink_chain_nonexistent() {
        let result = FilesystemPermissions::resolve_symlink_chain(
            Path::new("/nonexistent/path"), 40
        );
        // Non-existent path is not a symlink, so it returns Ok
        assert!(result.is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn test_resolve_symlink_chain_real_symlink() {
        let tmp = tempfile::TempDir::new().unwrap();
        let target = tmp.path().join("target.txt");
        std::fs::write(&target, "data").unwrap();
        let link = tmp.path().join("link.txt");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let resolved = FilesystemPermissions::resolve_symlink_chain(&link, 40).unwrap();
        assert_eq!(resolved, target);
    }

    #[test]
    fn test_validate_symlink_target_non_symlink() {
        let tmp = tempfile::TempDir::new().unwrap();
        let file = tmp.path().join("file.txt");
        std::fs::write(&file, "x").unwrap();
        let perms = FilesystemPermissions::new(tmp.path());
        assert!(perms.validate_symlink_target(&file).is_ok());
    }

    // ════════════════════════════════════════════════════════
    // Path canonicalization tests
    // ════════════════════════════════════════════════════════

    #[test]
    fn test_canonicalize_existing() {
        let tmp = tempfile::TempDir::new().unwrap();
        let file = tmp.path().join("exist.txt");
        std::fs::write(&file, "x").unwrap();
        let perms = FilesystemPermissions::new(tmp.path());
        let canon = perms.canonicalize(Path::new("exist.txt"));
        // Should resolve to the real absolute path
        assert!(canon.is_absolute());
    }

    #[test]
    fn test_normalize_path_removes_dot() {
        let normalized = FilesystemPermissions::normalize_path(Path::new("/a/./b/./c"));
        assert_eq!(normalized, PathBuf::from("/a/b/c"));
    }

    #[test]
    fn test_normalize_path_resolves_dotdot() {
        let normalized = FilesystemPermissions::normalize_path(Path::new("/a/b/../c"));
        assert_eq!(normalized, PathBuf::from("/a/c"));
    }

    #[test]
    fn test_normalize_path_multiple_dotdot() {
        let normalized = FilesystemPermissions::normalize_path(Path::new("/a/b/c/../../d"));
        assert_eq!(normalized, PathBuf::from("/a/d"));
    }

    #[test]
    fn test_normalize_path_no_escape_root() {
        let normalized = FilesystemPermissions::normalize_path(Path::new("/a/../.."));
        // Should not go above root
        assert!(normalized.to_string_lossy().starts_with("/"));
    }

    // ════════════════════════════════════════════════════════
    // Temporary directory detection tests
    // ════════════════════════════════════════════════════════

    #[test]
    fn test_is_temp_path() {
        assert!(FilesystemPermissions::is_temp_path(Path::new("/tmp/foo")));
        assert!(FilesystemPermissions::is_temp_path(Path::new("/var/tmp/bar")));
        assert!(FilesystemPermissions::is_temp_path(Path::new("/var/folders/xx/yy")));
        assert!(!FilesystemPermissions::is_temp_path(Path::new("/home/user/project/src")));
    }

    #[test]
    fn test_is_build_output_path() {
        assert!(FilesystemPermissions::is_build_output_path(Path::new("/project/target/debug/app")));
        assert!(FilesystemPermissions::is_build_output_path(Path::new("/project/node_modules/foo")));
        assert!(FilesystemPermissions::is_build_output_path(Path::new("/project/dist/bundle.js")));
        assert!(!FilesystemPermissions::is_build_output_path(Path::new("/project/src/main.rs")));
    }

    // ════════════════════════════════════════════════════════
    // Project boundary enforcement tests
    // ════════════════════════════════════════════════════════

    #[test]
    fn test_enforce_boundary_inside() {
        let tmp = tempfile::TempDir::new().unwrap();
        let file = tmp.path().join("src/main.rs");
        std::fs::create_dir_all(tmp.path().join("src")).unwrap();
        std::fs::write(&file, "fn main() {}").unwrap();
        let perms = FilesystemPermissions::new(tmp.path());
        assert!(perms.enforce_project_boundary(&file).is_ok());
    }

    #[test]
    fn test_enforce_boundary_outside() {
        let tmp = tempfile::TempDir::new().unwrap();
        let perms = FilesystemPermissions::new(tmp.path());
        let result = perms.enforce_project_boundary(Path::new("/usr/bin/ls"));
        assert!(result.is_err());
    }

    #[test]
    fn test_has_path_traversal() {
        assert!(FilesystemPermissions::has_path_traversal(Path::new("../escape")));
        assert!(FilesystemPermissions::has_path_traversal(Path::new("a/../../b")));
        assert!(!FilesystemPermissions::has_path_traversal(Path::new("a/b/c")));
        assert!(!FilesystemPermissions::has_path_traversal(Path::new("./a/b")));
    }

    #[test]
    fn test_check_traversal_escape_safe() {
        let tmp = tempfile::TempDir::new().unwrap();
        let perms = FilesystemPermissions::new(tmp.path());
        // a/../b normalizes to just "b" within cwd
        let result = perms.check_traversal_escape(Path::new("a/../b"));
        assert!(result.is_ok());
    }

    #[test]
    fn test_check_traversal_escape_dangerous() {
        let tmp = tempfile::TempDir::new().unwrap();
        let perms = FilesystemPermissions::new(tmp.path());
        // Going way above project root
        let result = perms.check_traversal_escape(Path::new("../../../../etc/passwd"));
        assert!(result.is_err());
    }

    // ════════════════════════════════════════════════════════
    // Gitignore-aware filtering tests
    // ════════════════════════════════════════════════════════

    #[test]
    fn test_matches_gitignore_build_dirs() {
        assert!(FilesystemPermissions::matches_gitignore_patterns(Path::new("/project/target/debug/app")));
        assert!(FilesystemPermissions::matches_gitignore_patterns(Path::new("/project/node_modules/pkg")));
        assert!(FilesystemPermissions::matches_gitignore_patterns(Path::new("/project/__pycache__/mod.pyc")));
    }

    #[test]
    fn test_matches_gitignore_file_extensions() {
        assert!(FilesystemPermissions::matches_gitignore_patterns(Path::new("module.pyc")));
        assert!(FilesystemPermissions::matches_gitignore_patterns(Path::new("output.log")));
        assert!(FilesystemPermissions::matches_gitignore_patterns(Path::new("object.o")));
    }

    #[test]
    fn test_matches_gitignore_os_files() {
        assert!(FilesystemPermissions::matches_gitignore_patterns(Path::new(".DS_Store")));
        assert!(FilesystemPermissions::matches_gitignore_patterns(Path::new("dir/Thumbs.db")));
    }

    #[test]
    fn test_not_matches_gitignore_source() {
        assert!(!FilesystemPermissions::matches_gitignore_patterns(Path::new("src/main.rs")));
        assert!(!FilesystemPermissions::matches_gitignore_patterns(Path::new("README.md")));
    }

    #[test]
    fn test_filter_gitignored() {
        let paths = vec![
            PathBuf::from("src/main.rs"),
            PathBuf::from("target/debug/app"),
            PathBuf::from("node_modules/foo/index.js"),
            PathBuf::from("Cargo.toml"),
            PathBuf::from("cache.log"),
        ];
        let filtered = FilesystemPermissions::filter_gitignored(&paths);
        assert_eq!(filtered.len(), 2);
        assert!(filtered.contains(&PathBuf::from("src/main.rs")));
        assert!(filtered.contains(&PathBuf::from("Cargo.toml")));
    }
}
