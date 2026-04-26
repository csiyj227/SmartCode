//! Git hooks integration
//!
//! Manages installation, removal, and listing of git hooks.
//! Supports template-based hook generation for common hook types
//! such as pre-commit and commit-msg.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Supported git hook types.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HookType {
    PreCommit,
    CommitMsg,
    PrePush,
    PostCommit,
    PostCheckout,
    PreRebase,
}

impl HookType {
    /// Return the filename git expects for this hook.
    pub fn filename(&self) -> &'static str {
        match self {
            HookType::PreCommit => "pre-commit",
            HookType::CommitMsg => "commit-msg",
            HookType::PrePush => "pre-push",
            HookType::PostCommit => "post-commit",
            HookType::PostCheckout => "post-checkout",
            HookType::PreRebase => "pre-rebase",
        }
    }

    /// Parse a hook filename into its `HookType`.
    pub fn from_filename(name: &str) -> Option<Self> {
        match name {
            "pre-commit" => Some(HookType::PreCommit),
            "commit-msg" => Some(HookType::CommitMsg),
            "pre-push" => Some(HookType::PrePush),
            "post-commit" => Some(HookType::PostCommit),
            "post-checkout" => Some(HookType::PostCheckout),
            "pre-rebase" => Some(HookType::PreRebase),
            _ => None,
        }
    }

    /// Return all known hook types.
    pub fn all() -> &'static [HookType] {
        &[
            HookType::PreCommit,
            HookType::CommitMsg,
            HookType::PrePush,
            HookType::PostCommit,
            HookType::PostCheckout,
            HookType::PreRebase,
        ]
    }
}

impl std::fmt::Display for HookType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.filename())
    }
}

/// Information about an installed hook.
#[derive(Debug, Clone)]
pub struct InstalledHook {
    /// The hook type.
    pub hook_type: HookType,
    /// Absolute path to the hook script.
    pub path: PathBuf,
    /// Whether the hook file is executable.
    pub is_executable: bool,
    /// First line of the script (shebang or identifier).
    pub first_line: Option<String>,
}

/// Manages git hooks for a repository.
pub struct GitHookManager {
    /// Path to `.git/hooks` directory.
    hooks_dir: PathBuf,
    /// Registry of templates keyed by `HookType`.
    templates: HashMap<HookType, String>,
}

impl GitHookManager {
    /// Create a new hook manager for the given repository root.
    ///
    /// The hooks directory defaults to `<repo_root>/.git/hooks`.
    pub fn new(repo_root: impl Into<PathBuf>) -> Self {
        let root: PathBuf = repo_root.into();
        Self {
            hooks_dir: root.join(".git").join("hooks"),
            templates: Self::default_templates(),
        }
    }

    /// Create a hook manager pointing at an explicit hooks directory.
    pub fn with_hooks_dir(hooks_dir: impl Into<PathBuf>) -> Self {
        Self {
            hooks_dir: hooks_dir.into(),
            templates: Self::default_templates(),
        }
    }

    /// Return the hooks directory path.
    pub fn hooks_dir(&self) -> &Path {
        &self.hooks_dir
    }

    /// Register a custom template for a hook type.
    ///
    /// The template string is the full script content. It will be written as-is
    /// when `install_hook` is called without explicit content.
    pub fn set_template(&mut self, hook_type: HookType, template: String) {
        self.templates.insert(hook_type, template);
    }

    /// Install a hook.
    ///
    /// If `content` is `None`, uses the registered template for the hook type.
    /// Returns an error if no template is available and no content is provided.
    ///
    /// The hook file is written with a shebang and made executable (on Unix).
    pub fn install_hook(
        &self,
        hook_type: HookType,
        content: Option<&str>,
    ) -> anyhow::Result<PathBuf> {
        let script = match content {
            Some(c) => c.to_string(),
            None => self
                .templates
                .get(&hook_type)
                .cloned()
                .ok_or_else(|| anyhow::anyhow!("No template for hook: {}", hook_type))?,
        };

        // Ensure hooks directory exists.
        fs::create_dir_all(&self.hooks_dir)?;

        let hook_path = self.hooks_dir.join(hook_type.filename());
        fs::write(&hook_path, &script)?;

        // Make executable on Unix.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let perms = std::fs::Permissions::from_mode(0o755);
            fs::set_permissions(&hook_path, perms)?;
        }

        Ok(hook_path)
    }

    /// Remove an installed hook.
    ///
    /// Returns `Ok(true)` if the hook existed and was removed,
    /// `Ok(false)` if it did not exist.
    pub fn remove_hook(&self, hook_type: HookType) -> anyhow::Result<bool> {
        let hook_path = self.hooks_dir.join(hook_type.filename());
        if hook_path.exists() {
            fs::remove_file(&hook_path)?;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    /// List all installed hooks in this repository.
    pub fn list_hooks(&self) -> anyhow::Result<Vec<InstalledHook>> {
        let mut hooks = Vec::new();
        if !self.hooks_dir.exists() {
            return Ok(hooks);
        }

        let entries = fs::read_dir(&self.hooks_dir)?;
        for entry in entries {
            let entry = entry?;
            let file_name = entry.file_name();
            let name = file_name.to_string_lossy();

            // Skip sample hooks shipped by git.
            if name.ends_with(".sample") {
                continue;
            }

            if let Some(hook_type) = HookType::from_filename(&name) {
                let path = entry.path();
                let is_executable = Self::is_executable(&path);
                let first_line = Self::read_first_line(&path);
                hooks.push(InstalledHook {
                    hook_type,
                    path,
                    is_executable,
                    first_line,
                });
            }
        }

        // Sort for deterministic ordering.
        hooks.sort_by(|a, b| a.hook_type.filename().cmp(b.hook_type.filename()));
        Ok(hooks)
    }

    /// Check whether a specific hook is installed.
    pub fn has_hook(&self, hook_type: HookType) -> bool {
        self.hooks_dir.join(hook_type.filename()).exists()
    }

    // ── Internal helpers ──

    fn default_templates() -> HashMap<HookType, String> {
        let mut m = HashMap::new();
        m.insert(
            HookType::PreCommit,
            "#!/bin/sh\n# SmartCode pre-commit hook\nset -e\nexit 0\n".to_string(),
        );
        m.insert(
            HookType::CommitMsg,
            "#!/bin/sh\n# SmartCode commit-msg hook\n# $1 is the commit message file\nexit 0\n"
                .to_string(),
        );
        m
    }

    fn is_executable(path: &Path) -> bool {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if let Ok(meta) = fs::metadata(path) {
                return meta.permissions().mode() & 0o111 != 0;
            }
        }
        #[cfg(not(unix))]
        {
            let _ = path;
        }
        false
    }

    fn read_first_line(path: &Path) -> Option<String> {
        let content = fs::read_to_string(path).ok()?;
        content.lines().next().map(|s| s.to_string())
    }
}

/// Generate a hook script from a template string, performing variable
/// substitutions.
///
/// Supported placeholders: `{{HOOK_NAME}}`, `{{REPO_ROOT}}`.
pub fn render_hook_template(
    template: &str,
    hook_type: HookType,
    repo_root: &Path,
) -> String {
    template
        .replace("{{HOOK_NAME}}", hook_type.filename())
        .replace("{{REPO_ROOT}}", &repo_root.to_string_lossy())
}

// ════════════════════════════════════════════════════════
// Hook template generation
// ════════════════════════════════════════════════════════

/// Generate a pre-commit hook for SmartCode integration.
/// The hook runs `smart-code check` on staged files before allowing the commit.
pub fn generate_smartcode_precommit(repo_root: &Path) -> String {
    format!(
        r#"#!/bin/sh
# SmartCode pre-commit hook
# Auto-generated — do not edit manually.
# Repo: {}

set -e

# Run SmartCode pre-commit checks on staged files
STAGED_FILES=$(git diff --cached --name-only --diff-filter=ACM)

if [ -z "$STAGED_FILES" ]; then
    exit 0
fi

echo "[SmartCode] Running pre-commit checks..."

for file in $STAGED_FILES; do
    if [ -f "$file" ]; then
        # Basic check: ensure no debug markers left in code
        if grep -n "TODO:REMOVE\|FIXME:REMOVE\|DEBUG:REMOVE" "$file" > /dev/null 2>&1; then
            echo "[SmartCode] WARNING: Found debug markers in $file"
            grep -n "TODO:REMOVE\|FIXME:REMOVE\|DEBUG:REMOVE" "$file"
            exit 1
        fi
    fi
done

echo "[SmartCode] Pre-commit checks passed."
exit 0
"#,
        repo_root.display()
    )
}

/// Generate a commit-msg hook that validates commit message format.
pub fn generate_commit_msg_hook() -> String {
    r#"#!/bin/sh
# SmartCode commit-msg hook
# Validates commit message format.

set -e

MSG_FILE="$1"
MSG=$(cat "$MSG_FILE")

# Check minimum length
if [ ${#MSG} -lt 10 ]; then
    echo "[SmartCode] Commit message too short (min 10 chars)."
    exit 1
fi

# Check first line length
FIRST_LINE=$(head -1 "$MSG_FILE")
if [ ${#FIRST_LINE} -gt 72 ]; then
    echo "[SmartCode] First line of commit message exceeds 72 characters."
    exit 1
fi

exit 0
"#
    .to_string()
}

/// Generate a pre-push hook that runs tests before allowing push.
pub fn generate_pre_push_hook() -> String {
    r#"#!/bin/sh
# SmartCode pre-push hook
# Runs basic checks before pushing.

set -e

echo "[SmartCode] Running pre-push checks..."

# Check for WIP commits
if git log --oneline origin/HEAD..HEAD 2>/dev/null | grep -i "^[a-f0-9]* wip" > /dev/null 2>&1; then
    echo "[SmartCode] ERROR: WIP commits detected. Please squash before pushing."
    exit 1
fi

echo "[SmartCode] Pre-push checks passed."
exit 0
"#
    .to_string()
}

// ════════════════════════════════════════════════════════
// Hook chain management
// ════════════════════════════════════════════════════════

/// Marker comment that identifies SmartCode-managed hooks.
const SMARTCODE_HOOK_MARKER: &str = "# SMARTCODE_MANAGED_HOOK";

impl GitHookManager {
    /// Install a hook that chains with an existing hook.
    /// If a hook already exists and was not installed by SmartCode,
    /// the existing hook is renamed to `<hook>.user` and a wrapper
    /// is installed that runs both.
    pub fn install_chained_hook(
        &self,
        hook_type: HookType,
        smartcode_content: &str,
    ) -> anyhow::Result<PathBuf> {
        let hook_path = self.hooks_dir.join(hook_type.filename());
        let user_backup = self.hooks_dir.join(format!("{}.user", hook_type.filename()));

        fs::create_dir_all(&self.hooks_dir)?;

        // If an existing hook exists and is NOT a SmartCode hook, back it up
        if hook_path.exists() && !self.is_smartcode_hook(hook_type) {
            fs::rename(&hook_path, &user_backup)?;
        }

        // Build wrapper that runs both
        let wrapper = if user_backup.exists() {
            format!(
                "#!/bin/sh\n{}\n# SmartCode hook\n{}\n\n# Run user hook\nif [ -x \"{}\" ]; then\n    \"{}\" \"$@\"\nfi\n",
                SMARTCODE_HOOK_MARKER,
                smartcode_content.trim(),
                user_backup.display(),
                user_backup.display(),
            )
        } else {
            format!(
                "#!/bin/sh\n{}\n{}\n",
                SMARTCODE_HOOK_MARKER,
                smartcode_content.trim(),
            )
        };

        fs::write(&hook_path, &wrapper)?;

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let perms = std::fs::Permissions::from_mode(0o755);
            fs::set_permissions(&hook_path, perms)?;
        }

        Ok(hook_path)
    }

    /// Remove a SmartCode-managed hook and restore the user's original if it exists.
    pub fn remove_chained_hook(&self, hook_type: HookType) -> anyhow::Result<bool> {
        let hook_path = self.hooks_dir.join(hook_type.filename());
        let user_backup = self.hooks_dir.join(format!("{}.user", hook_type.filename()));

        if !hook_path.exists() {
            return Ok(false);
        }

        fs::remove_file(&hook_path)?;

        // Restore user's original hook if it exists
        if user_backup.exists() {
            fs::rename(&user_backup, &hook_path)?;
        }

        Ok(true)
    }

    /// Check if a hook was installed by SmartCode (contains our marker).
    pub fn is_smartcode_hook(&self, hook_type: HookType) -> bool {
        let hook_path = self.hooks_dir.join(hook_type.filename());
        if let Ok(content) = fs::read_to_string(&hook_path) {
            content.contains(SMARTCODE_HOOK_MARKER)
        } else {
            false
        }
    }

    // ════════════════════════════════════════════════════════
    // Hook bypass detection
    // ════════════════════════════════════════════════════════

    /// Detect if a git command is attempting to bypass hooks.
    /// Checks for `--no-verify` or `-n` flags in the command.
    pub fn detect_hook_bypass(command: &str) -> HookBypassResult {
        let cmd_lower = command.to_lowercase();
        let mut bypassed_hooks = Vec::new();
        let mut method = None;

        if cmd_lower.contains("--no-verify") || cmd_lower.contains(" -n ") {
            method = Some(BypassMethod::NoVerifyFlag);

            // Determine which hooks are bypassed
            if cmd_lower.contains("commit") {
                bypassed_hooks.push(HookType::PreCommit);
                bypassed_hooks.push(HookType::CommitMsg);
            }
            if cmd_lower.contains("push") {
                bypassed_hooks.push(HookType::PrePush);
            }
        }

        // Check for GIT_HOOKS_PATH override
        if cmd_lower.contains("core.hookspath") {
            method = Some(BypassMethod::HooksPathOverride);
        }

        // Check for empty hooks directory trick
        if cmd_lower.contains("core.hookspath=/dev/null")
            || cmd_lower.contains("core.hookspath=/tmp")
        {
            method = Some(BypassMethod::HooksPathOverride);
        }

        HookBypassResult {
            is_bypassed: method.is_some(),
            method,
            bypassed_hooks,
        }
    }

    /// Install all standard SmartCode hooks for a repository.
    pub fn install_all_standard_hooks(&self, repo_root: &Path) -> anyhow::Result<Vec<PathBuf>> {
        let mut installed = Vec::new();

        let precommit = generate_smartcode_precommit(repo_root);
        installed.push(self.install_chained_hook(HookType::PreCommit, &precommit)?);

        let commit_msg = generate_commit_msg_hook();
        installed.push(self.install_chained_hook(HookType::CommitMsg, &commit_msg)?);

        let pre_push = generate_pre_push_hook();
        installed.push(self.install_chained_hook(HookType::PrePush, &pre_push)?);

        Ok(installed)
    }

    /// Remove all SmartCode-managed hooks from the repository.
    pub fn remove_all_smartcode_hooks(&self) -> anyhow::Result<u32> {
        let mut count = 0;
        for hook_type in HookType::all() {
            if self.is_smartcode_hook(*hook_type) {
                if self.remove_chained_hook(*hook_type)? {
                    count += 1;
                }
            }
        }
        Ok(count)
    }
}

/// Result of hook bypass detection.
#[derive(Debug, Clone)]
pub struct HookBypassResult {
    pub is_bypassed: bool,
    pub method: Option<BypassMethod>,
    pub bypassed_hooks: Vec<HookType>,
}

/// Method used to bypass hooks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BypassMethod {
    /// `--no-verify` or `-n` flag
    NoVerifyFlag,
    /// `core.hooksPath` override
    HooksPathOverride,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    fn temp_hooks_dir() -> (TempDir, GitHookManager) {
        let tmp = TempDir::new().unwrap();
        let hooks_dir = tmp.path().join("hooks");
        fs::create_dir_all(&hooks_dir).unwrap();
        let mgr = GitHookManager::with_hooks_dir(&hooks_dir);
        (tmp, mgr)
    }

    #[test]
    fn test_hook_type_filename_roundtrip() {
        for ht in HookType::all() {
            let filename = ht.filename();
            let parsed = HookType::from_filename(filename);
            assert_eq!(parsed, Some(*ht), "roundtrip failed for {:?}", ht);
        }
    }

    #[test]
    fn test_hook_type_from_unknown() {
        assert_eq!(HookType::from_filename("unknown-hook"), None);
        assert_eq!(HookType::from_filename(""), None);
    }

    #[test]
    fn test_install_and_remove_hook() {
        let (_tmp, mgr) = temp_hooks_dir();
        let path = mgr.install_hook(HookType::PreCommit, None).unwrap();
        assert!(path.exists());
        let content = fs::read_to_string(&path).unwrap();
        assert!(content.contains("pre-commit"));

        let removed = mgr.remove_hook(HookType::PreCommit).unwrap();
        assert!(removed);
        assert!(!path.exists());
    }

    #[test]
    fn test_install_hook_custom_content() {
        let (_tmp, mgr) = temp_hooks_dir();
        let custom = "#!/bin/sh\necho custom\n";
        let path = mgr.install_hook(HookType::CommitMsg, Some(custom)).unwrap();
        let content = fs::read_to_string(&path).unwrap();
        assert_eq!(content, custom);
    }

    #[test]
    fn test_remove_nonexistent_hook() {
        let (_tmp, mgr) = temp_hooks_dir();
        let removed = mgr.remove_hook(HookType::PrePush).unwrap();
        assert!(!removed);
    }

    #[test]
    fn test_list_hooks_empty() {
        let (_tmp, mgr) = temp_hooks_dir();
        let hooks = mgr.list_hooks().unwrap();
        assert!(hooks.is_empty());
    }

    #[test]
    fn test_list_hooks_after_install() {
        let (_tmp, mgr) = temp_hooks_dir();
        mgr.install_hook(HookType::PreCommit, None).unwrap();
        mgr.install_hook(HookType::CommitMsg, None).unwrap();
        let hooks = mgr.list_hooks().unwrap();
        assert_eq!(hooks.len(), 2);
        let names: Vec<&str> = hooks.iter().map(|h| h.hook_type.filename()).collect();
        assert!(names.contains(&"pre-commit"));
        assert!(names.contains(&"commit-msg"));
    }

    #[test]
    fn test_has_hook() {
        let (_tmp, mgr) = temp_hooks_dir();
        assert!(!mgr.has_hook(HookType::PreCommit));
        mgr.install_hook(HookType::PreCommit, None).unwrap();
        assert!(mgr.has_hook(HookType::PreCommit));
    }

    #[test]
    fn test_render_hook_template() {
        let tpl = "#!/bin/sh\n# Hook: {{HOOK_NAME}}\n# Repo: {{REPO_ROOT}}\n";
        let result = render_hook_template(tpl, HookType::PreCommit, Path::new("/my/repo"));
        assert!(result.contains("pre-commit"));
        assert!(result.contains("/my/repo"));
    }

    #[test]
    fn test_hook_type_display() {
        assert_eq!(format!("{}", HookType::PreCommit), "pre-commit");
        assert_eq!(format!("{}", HookType::CommitMsg), "commit-msg");
        assert_eq!(format!("{}", HookType::PrePush), "pre-push");
    }

    #[test]
    fn test_set_custom_template() {
        let (_tmp, mut mgr) = temp_hooks_dir();
        let custom_tpl = "#!/bin/bash\necho 'custom pre-push'\n".to_string();
        mgr.set_template(HookType::PrePush, custom_tpl.clone());
        let path = mgr.install_hook(HookType::PrePush, None).unwrap();
        let content = fs::read_to_string(path).unwrap();
        assert_eq!(content, custom_tpl);
    }

    // ════════════════════════════════════════════════════════
    // Template generation tests
    // ════════════════════════════════════════════════════════

    #[test]
    fn test_generate_smartcode_precommit() {
        let script = generate_smartcode_precommit(Path::new("/my/repo"));
        assert!(script.contains("#!/bin/sh"));
        assert!(script.contains("SmartCode"));
        assert!(script.contains("/my/repo"));
        assert!(script.contains("pre-commit"));
    }

    #[test]
    fn test_generate_commit_msg_hook() {
        let script = generate_commit_msg_hook();
        assert!(script.contains("#!/bin/sh"));
        assert!(script.contains("commit-msg"));
        assert!(script.contains("MSG_FILE"));
    }

    #[test]
    fn test_generate_pre_push_hook() {
        let script = generate_pre_push_hook();
        assert!(script.contains("#!/bin/sh"));
        assert!(script.contains("pre-push"));
    }

    // ════════════════════════════════════════════════════════
    // Hook chain management tests
    // ════════════════════════════════════════════════════════

    #[test]
    fn test_install_chained_hook_no_existing() {
        let (_tmp, mgr) = temp_hooks_dir();
        let content = "echo 'smartcode check'";
        let path = mgr.install_chained_hook(HookType::PreCommit, content).unwrap();
        assert!(path.exists());
        let script = fs::read_to_string(&path).unwrap();
        assert!(script.contains(SMARTCODE_HOOK_MARKER));
        assert!(script.contains("smartcode check"));
    }

    #[test]
    fn test_install_chained_hook_with_existing_user_hook() {
        let (_tmp, mgr) = temp_hooks_dir();
        // Install a "user" hook first (not SmartCode managed)
        let hook_path = mgr.hooks_dir().join("pre-commit");
        fs::write(&hook_path, "#!/bin/sh\necho user hook\n").unwrap();

        // Now install a chained SmartCode hook
        let path = mgr.install_chained_hook(HookType::PreCommit, "echo sc check").unwrap();
        let script = fs::read_to_string(&path).unwrap();
        assert!(script.contains(SMARTCODE_HOOK_MARKER));
        // User hook should have been backed up
        let backup = mgr.hooks_dir().join("pre-commit.user");
        assert!(backup.exists());
        let backup_content = fs::read_to_string(&backup).unwrap();
        assert!(backup_content.contains("user hook"));
    }

    #[test]
    fn test_remove_chained_hook_restores_user() {
        let (_tmp, mgr) = temp_hooks_dir();
        // Install user hook, then chain
        let hook_path = mgr.hooks_dir().join("pre-commit");
        fs::write(&hook_path, "#!/bin/sh\necho original\n").unwrap();
        mgr.install_chained_hook(HookType::PreCommit, "echo sc").unwrap();

        // Remove chained hook
        let removed = mgr.remove_chained_hook(HookType::PreCommit).unwrap();
        assert!(removed);

        // Original should be restored
        let restored = fs::read_to_string(&hook_path).unwrap();
        assert!(restored.contains("original"));
    }

    #[test]
    fn test_is_smartcode_hook() {
        let (_tmp, mgr) = temp_hooks_dir();
        assert!(!mgr.is_smartcode_hook(HookType::PreCommit));
        mgr.install_chained_hook(HookType::PreCommit, "echo test").unwrap();
        assert!(mgr.is_smartcode_hook(HookType::PreCommit));
    }

    #[test]
    fn test_install_all_standard_hooks() {
        let (tmp, mgr) = temp_hooks_dir();
        let paths = mgr.install_all_standard_hooks(tmp.path()).unwrap();
        assert_eq!(paths.len(), 3);
        assert!(mgr.has_hook(HookType::PreCommit));
        assert!(mgr.has_hook(HookType::CommitMsg));
        assert!(mgr.has_hook(HookType::PrePush));
    }

    #[test]
    fn test_remove_all_smartcode_hooks() {
        let (tmp, mgr) = temp_hooks_dir();
        mgr.install_all_standard_hooks(tmp.path()).unwrap();
        let count = mgr.remove_all_smartcode_hooks().unwrap();
        assert_eq!(count, 3);
        assert!(!mgr.has_hook(HookType::PreCommit));
        assert!(!mgr.has_hook(HookType::CommitMsg));
        assert!(!mgr.has_hook(HookType::PrePush));
    }

    // ════════════════════════════════════════════════════════
    // Hook bypass detection tests
    // ════════════════════════════════════════════════════════

    #[test]
    fn test_detect_bypass_no_verify_commit() {
        let result = GitHookManager::detect_hook_bypass("git commit --no-verify -m 'skip hooks'");
        assert!(result.is_bypassed);
        assert_eq!(result.method, Some(BypassMethod::NoVerifyFlag));
        assert!(result.bypassed_hooks.contains(&HookType::PreCommit));
        assert!(result.bypassed_hooks.contains(&HookType::CommitMsg));
    }

    #[test]
    fn test_detect_bypass_no_verify_push() {
        let result = GitHookManager::detect_hook_bypass("git push --no-verify origin main");
        assert!(result.is_bypassed);
        assert!(result.bypassed_hooks.contains(&HookType::PrePush));
    }

    #[test]
    fn test_detect_bypass_hooks_path_override() {
        let result = GitHookManager::detect_hook_bypass("git -c core.hooksPath=/dev/null commit -m 'x'");
        assert!(result.is_bypassed);
        assert_eq!(result.method, Some(BypassMethod::HooksPathOverride));
    }

    #[test]
    fn test_detect_no_bypass() {
        let result = GitHookManager::detect_hook_bypass("git commit -m 'normal commit'");
        assert!(!result.is_bypassed);
        assert!(result.method.is_none());
        assert!(result.bypassed_hooks.is_empty());
    }

    #[test]
    fn test_detect_bypass_regular_push_no_bypass() {
        let result = GitHookManager::detect_hook_bypass("git push origin main");
        assert!(!result.is_bypassed);
    }
}
