use std::collections::{HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Maximum number of checkpoints per session (circular buffer)
const MAX_CHECKPOINTS: usize = 100;

/// Restore action taken for a file during rewind
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RestoreAction {
    /// File content restored from backup
    Restored,
    /// File was created after checkpoint — deleted
    Deleted,
    /// File unchanged (content matches backup)
    Unchanged,
}

impl std::fmt::Display for RestoreAction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RestoreAction::Restored => write!(f, "Restored"),
            RestoreAction::Deleted => write!(f, "Deleted"),
            RestoreAction::Unchanged => write!(f, "Unchanged"),
        }
    }
}

/// Backup record for a single file at a point in time.
///
/// `backup_path = None` means the file did not exist at this checkpoint
/// (it was created after this point). On restore, such files are deleted.
#[derive(Debug, Clone)]
pub struct FileBackup {
    /// The original file path
    pub original_path: PathBuf,
    /// Path to the backup copy on disk (None = file didn't exist)
    pub backup_path: Option<PathBuf>,
    /// FNV-1a hash of the content at backup time
    pub content_hash: u64,
}

/// A checkpoint capturing file state at a specific message turn.
///
/// Replicates SmartCode's `FileHistorySnapshot` — one per user message turn,
/// containing backup metadata for all tracked files.
#[derive(Debug, Clone)]
pub struct Checkpoint {
    /// Monotonically increasing sequence number
    pub sequence: u64,
    /// Index into `AgentEngine.messages` — the user message that started this turn
    pub message_index: usize,
    /// Backup metadata for each tracked file at this point
    pub file_backups: HashMap<PathBuf, FileBackup>,
    /// When this checkpoint was created
    pub timestamp: SystemTime,
}

/// Manages file checkpoints for a session.
///
/// Replicates SmartCode's `fileHistory.ts`:
/// - `track_file()` → `fileHistoryTrackEdit()`: backup file before first edit
/// - `create_checkpoint()` → `fileHistoryMakeSnapshot()`: snapshot all tracked files after a turn
/// - `restore_to()` → `fileHistoryRewind()` + `applySnapshot()`: restore files from checkpoint
pub struct CheckpointManager {
    /// Session identifier
    session_id: String,
    /// Directory for backup files: `~/.config/smart-code/file-history/{session_id}/`
    backup_dir: PathBuf,
    /// Ordered list of checkpoints (max MAX_CHECKPOINTS)
    checkpoints: Vec<Checkpoint>,
    /// All files ever edited in this session
    tracked_files: HashSet<PathBuf>,
    /// Latest backup info per file (used to detect changes between checkpoints)
    latest_backups: HashMap<PathBuf, FileBackup>,
    /// Initial backup per file (from track_file, before any edits)
    /// Used as fallback when rewinding past the first checkpoint
    initial_backups: HashMap<PathBuf, FileBackup>,
    /// Next sequence number
    sequence: u64,
}

impl CheckpointManager {
    /// Create a new checkpoint manager for the given session.
    ///
    /// Creates the backup directory on disk if it doesn't exist.
    pub fn new(session_id: &str) -> io::Result<Self> {
        let backup_dir = dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("smart-code")
            .join("file-history")
            .join(session_id);
        std::fs::create_dir_all(&backup_dir)?;

        Ok(Self {
            session_id: session_id.to_string(),
            backup_dir,
            checkpoints: Vec::new(),
            tracked_files: HashSet::new(),
            latest_backups: HashMap::new(),
            initial_backups: HashMap::new(),
            sequence: 0,
        })
    }

    /// Create a manager with a custom backup directory (for testing).
    #[cfg(test)]
    pub fn with_backup_dir(session_id: &str, backup_dir: PathBuf) -> io::Result<Self> {
        std::fs::create_dir_all(&backup_dir)?;
        Ok(Self {
            session_id: session_id.to_string(),
            backup_dir,
            checkpoints: Vec::new(),
            tracked_files: HashSet::new(),
            latest_backups: HashMap::new(),
            initial_backups: HashMap::new(),
            sequence: 0,
        })
    }

    /// Register a file for tracking and back up its current content.
    ///
    /// Idempotent: if the file is already tracked, this is a no-op.
    /// Replicates SmartCode's `fileHistoryTrackEdit()`.
    pub fn track_file(&mut self, path: &Path) -> io::Result<()> {
        let canonical = normalize_path(path);
        if self.tracked_files.contains(&canonical) {
            return Ok(()); // Already tracked — idempotent
        }
        self.tracked_files.insert(canonical.clone());

        // Backup current state
        let backup = if canonical.exists() {
            let content = std::fs::read(&canonical)?;
            let hash = content_hash(&content);
            let backup_path = self.backup_file_path(&canonical, self.sequence);
            std::fs::write(&backup_path, &content)?;
            FileBackup {
                original_path: canonical.clone(),
                backup_path: Some(backup_path),
                content_hash: hash,
            }
        } else {
            // File doesn't exist yet — record as "didn't exist"
            FileBackup {
                original_path: canonical.clone(),
                backup_path: None,
                content_hash: 0,
            }
        };

        self.initial_backups.insert(canonical.clone(), backup.clone());
        self.latest_backups.insert(canonical, backup);
        Ok(())
    }

    /// Create a checkpoint after a message turn completes.
    ///
    /// Iterates all tracked files, creates new backups for any that changed
    /// since the last checkpoint. Replicates SmartCode's `fileHistoryMakeSnapshot()`.
    pub fn create_checkpoint(&mut self, message_index: usize) -> io::Result<()> {
        self.sequence += 1;
        let seq = self.sequence;
        let mut file_backups = HashMap::new();

        for path in &self.tracked_files {
            let backup = if path.exists() {
                let content = std::fs::read(path)?;
                let hash = content_hash(&content);

                // Check if content changed since last backup
                let needs_new_backup = self.latest_backups.get(path)
                    .map(|prev| prev.content_hash != hash)
                    .unwrap_or(true);

                if needs_new_backup {
                    let backup_path = self.backup_file_path(path, seq);
                    std::fs::write(&backup_path, &content)?;
                    FileBackup {
                        original_path: path.clone(),
                        backup_path: Some(backup_path),
                        content_hash: hash,
                    }
                } else {
                    // Reuse previous backup (file unchanged)
                    self.latest_backups.get(path).cloned().unwrap_or_else(|| FileBackup {
                        original_path: path.clone(),
                        backup_path: None,
                        content_hash: 0,
                    })
                }
            } else {
                // File was deleted since last checkpoint
                FileBackup {
                    original_path: path.clone(),
                    backup_path: None,
                    content_hash: 0,
                }
            };

            self.latest_backups.insert(path.clone(), backup.clone());
            file_backups.insert(path.clone(), backup);
        }

        let checkpoint = Checkpoint {
            sequence: seq,
            message_index,
            file_backups,
            timestamp: SystemTime::now(),
        };
        self.checkpoints.push(checkpoint);

        // Circular buffer: evict oldest if over limit
        if self.checkpoints.len() > MAX_CHECKPOINTS {
            self.checkpoints.remove(0);
        }

        tracing::debug!(
            "Checkpoint #{} created at message_index={}, tracking {} files",
            seq, message_index, self.tracked_files.len()
        );
        Ok(())
    }

    /// Find the checkpoint for a given message index.
    ///
    /// Returns the most recent checkpoint with `message_index <= target`.
    pub fn find_checkpoint(&self, target_index: usize) -> Option<&Checkpoint> {
        self.checkpoints.iter()
            .rev()
            .find(|cp| cp.message_index <= target_index)
    }

    /// Find the most recent checkpoint BEFORE the given message index.
    ///
    /// Returns the most recent checkpoint with `message_index < target`.
    /// Used by rewind: checkpoints are created after each turn, so to get
    /// the pre-edit state we need the previous turn's checkpoint.
    pub fn find_checkpoint_before(&self, target_index: usize) -> Option<&Checkpoint> {
        self.checkpoints.iter()
            .rev()
            .find(|cp| cp.message_index < target_index)
    }

    /// Restore all files to the state captured in the given checkpoint.
    ///
    /// Replicates SmartCode's `fileHistoryRewind()` + `applySnapshot()`:
    /// - If backup exists: copy backup content to original path
    /// - If backup is None: delete the file (it was created after this checkpoint)
    pub fn restore_to(&self, checkpoint: &Checkpoint) -> io::Result<Vec<(PathBuf, RestoreAction)>> {
        let mut results = Vec::new();

        for (path, backup) in &checkpoint.file_backups {
            match &backup.backup_path {
                Some(backup_path) => {
                    if !backup_path.exists() {
                        tracing::warn!("Backup file missing: {}", backup_path.display());
                        continue;
                    }
                    // Check if restoration is needed
                    if path.exists() {
                        let current = std::fs::read(path)?;
                        let current_hash = content_hash(&current);
                        if current_hash == backup.content_hash {
                            results.push((path.clone(), RestoreAction::Unchanged));
                            continue;
                        }
                    }
                    // Restore: copy backup to original location
                    if let Some(parent) = path.parent() {
                        std::fs::create_dir_all(parent)?;
                    }
                    std::fs::copy(backup_path, path)?;
                    tracing::info!("Restored file: {}", path.display());
                    results.push((path.clone(), RestoreAction::Restored));
                }
                None => {
                    // File didn't exist at this checkpoint — delete if it exists now
                    if path.exists() {
                        std::fs::remove_file(path)?;
                        tracing::info!("Deleted file (created after checkpoint): {}", path.display());
                        results.push((path.clone(), RestoreAction::Deleted));
                    } else {
                        results.push((path.clone(), RestoreAction::Unchanged));
                    }
                }
            }
        }

        Ok(results)
    }

    /// Restore all tracked files to their initial state (from track_file backups).
    ///
    /// Used as fallback when rewinding past the first checkpoint.
    /// The initial backup captures the file state before the very first edit.
    pub fn restore_to_initial(&self) -> io::Result<Vec<(PathBuf, RestoreAction)>> {
        let mut results = Vec::new();
        for (path, backup) in &self.initial_backups {
            match &backup.backup_path {
                Some(backup_path) => {
                    if !backup_path.exists() {
                        tracing::warn!("Initial backup file missing: {}", backup_path.display());
                        continue;
                    }
                    if path.exists() {
                        let current = std::fs::read(path)?;
                        if content_hash(&current) == backup.content_hash {
                            results.push((path.clone(), RestoreAction::Unchanged));
                            continue;
                        }
                    }
                    if let Some(parent) = path.parent() {
                        std::fs::create_dir_all(parent)?;
                    }
                    std::fs::copy(backup_path, path)?;
                    tracing::info!("Restored file to initial state: {}", path.display());
                    results.push((path.clone(), RestoreAction::Restored));
                }
                None => {
                    if path.exists() {
                        std::fs::remove_file(path)?;
                        tracing::info!("Deleted file (didn't exist initially): {}", path.display());
                        results.push((path.clone(), RestoreAction::Deleted));
                    } else {
                        results.push((path.clone(), RestoreAction::Unchanged));
                    }
                }
            }
        }
        Ok(results)
    }

    /// Remove all checkpoints after the given sequence number.
    ///
    /// Called after rewind to discard future checkpoints.
    pub fn truncate_after(&mut self, sequence: u64) {
        self.checkpoints.retain(|cp| cp.sequence <= sequence);
        // Update latest_backups to reflect the target checkpoint state
        if let Some(cp) = self.checkpoints.last() {
            self.latest_backups = cp.file_backups.iter()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
        }
    }

    /// Get the number of checkpoints
    pub fn checkpoint_count(&self) -> usize {
        self.checkpoints.len()
    }

    /// Get the number of tracked files
    pub fn tracked_file_count(&self) -> usize {
        self.tracked_files.len()
    }

    // ── Internal helpers ──

    /// Generate the backup file path for a given original path and sequence.
    fn backup_file_path(&self, original: &Path, sequence: u64) -> PathBuf {
        let hash = path_hash(original);
        self.backup_dir.join(format!("{}@v{}", hash, sequence))
    }
}

/// FNV-1a hash of byte content (fast, non-cryptographic).
fn content_hash(content: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &byte in content {
        hash ^= byte as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

/// Hash a file path to a 16-char hex string (for backup filenames).
fn path_hash(path: &Path) -> String {
    let h = content_hash(path.to_string_lossy().as_bytes());
    format!("{:016x}", h)
}

/// Normalize a path (resolve relative paths to absolute).
fn normalize_path(path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_manager(dir: &tempfile::TempDir) -> CheckpointManager {
        CheckpointManager::with_backup_dir("test-session", dir.path().join("backups")).unwrap()
    }

    #[test]
    fn test_new_creates_dir() {
        let dir = tempfile::TempDir::new().unwrap();
        let backup_dir = dir.path().join("backups");
        let _cm = CheckpointManager::with_backup_dir("s1", backup_dir.clone()).unwrap();
        assert!(backup_dir.exists());
    }

    #[test]
    fn test_track_file_existing() {
        let dir = tempfile::TempDir::new().unwrap();
        let mut cm = make_manager(&dir);

        // Create a test file
        let file = dir.path().join("test.txt");
        std::fs::write(&file, "hello").unwrap();

        cm.track_file(&file).unwrap();
        assert_eq!(cm.tracked_file_count(), 1);
        assert!(cm.latest_backups.contains_key(&file));
        assert!(cm.latest_backups[&file].backup_path.is_some());

        // Verify backup content
        let backup = cm.latest_backups[&file].backup_path.as_ref().unwrap();
        assert_eq!(std::fs::read_to_string(backup).unwrap(), "hello");
    }

    #[test]
    fn test_track_file_nonexistent() {
        let dir = tempfile::TempDir::new().unwrap();
        let mut cm = make_manager(&dir);

        let file = dir.path().join("does_not_exist.txt");
        cm.track_file(&file).unwrap();

        assert_eq!(cm.tracked_file_count(), 1);
        assert!(cm.latest_backups[&file].backup_path.is_none());
    }

    #[test]
    fn test_track_file_idempotent() {
        let dir = tempfile::TempDir::new().unwrap();
        let mut cm = make_manager(&dir);

        let file = dir.path().join("test.txt");
        std::fs::write(&file, "v1").unwrap();

        cm.track_file(&file).unwrap();
        let backup1 = cm.latest_backups[&file].backup_path.clone();

        // Modify file, track again — should be no-op
        std::fs::write(&file, "v2").unwrap();
        cm.track_file(&file).unwrap();
        let backup2 = cm.latest_backups[&file].backup_path.clone();

        assert_eq!(backup1, backup2); // Same backup (idempotent)
        assert_eq!(cm.tracked_file_count(), 1);
    }

    #[test]
    fn test_create_checkpoint() {
        let dir = tempfile::TempDir::new().unwrap();
        let mut cm = make_manager(&dir);

        let file = dir.path().join("test.txt");
        std::fs::write(&file, "v1").unwrap();

        cm.track_file(&file).unwrap();
        cm.create_checkpoint(0).unwrap();

        assert_eq!(cm.checkpoint_count(), 1);
        assert_eq!(cm.checkpoints[0].message_index, 0);
        assert!(cm.checkpoints[0].file_backups.contains_key(&file));
    }

    #[test]
    fn test_create_checkpoint_detects_changes() {
        let dir = tempfile::TempDir::new().unwrap();
        let mut cm = make_manager(&dir);

        let file = dir.path().join("test.txt");
        std::fs::write(&file, "v1").unwrap();

        cm.track_file(&file).unwrap();
        cm.create_checkpoint(0).unwrap();

        // Modify file
        std::fs::write(&file, "v2").unwrap();
        cm.create_checkpoint(2).unwrap();

        // Should have 2 checkpoints with different backups
        assert_eq!(cm.checkpoint_count(), 2);
        let bp1 = cm.checkpoints[0].file_backups[&file].backup_path.as_ref().unwrap();
        let bp2 = cm.checkpoints[1].file_backups[&file].backup_path.as_ref().unwrap();
        assert_ne!(bp1, bp2); // Different backup files
        assert_eq!(std::fs::read_to_string(bp1).unwrap(), "v1");
        assert_eq!(std::fs::read_to_string(bp2).unwrap(), "v2");
    }

    #[test]
    fn test_create_checkpoint_reuses_unchanged() {
        let dir = tempfile::TempDir::new().unwrap();
        let mut cm = make_manager(&dir);

        let file = dir.path().join("test.txt");
        std::fs::write(&file, "same").unwrap();

        cm.track_file(&file).unwrap();
        cm.create_checkpoint(0).unwrap();

        // File not modified
        cm.create_checkpoint(2).unwrap();

        // Should reuse the same backup
        let bp1 = &cm.checkpoints[0].file_backups[&file].backup_path;
        let bp2 = &cm.checkpoints[1].file_backups[&file].backup_path;
        assert_eq!(bp1, bp2);
    }

    #[test]
    fn test_find_checkpoint() {
        let dir = tempfile::TempDir::new().unwrap();
        let mut cm = make_manager(&dir);

        let file = dir.path().join("test.txt");
        std::fs::write(&file, "v1").unwrap();
        cm.track_file(&file).unwrap();

        cm.create_checkpoint(0).unwrap();
        cm.create_checkpoint(3).unwrap();
        cm.create_checkpoint(6).unwrap();

        // Exact match
        assert_eq!(cm.find_checkpoint(3).unwrap().message_index, 3);
        // Between checkpoints → most recent before target
        assert_eq!(cm.find_checkpoint(5).unwrap().message_index, 3);
        // Before all checkpoints
        assert_eq!(cm.find_checkpoint(0).unwrap().message_index, 0);
    }

    #[test]
    fn test_restore_to() {
        let dir = tempfile::TempDir::new().unwrap();
        let mut cm = make_manager(&dir);

        let file = dir.path().join("test.txt");
        std::fs::write(&file, "original").unwrap();
        cm.track_file(&file).unwrap();
        cm.create_checkpoint(0).unwrap();

        // Modify file
        std::fs::write(&file, "modified").unwrap();

        // Restore to checkpoint 0
        let cp = cm.find_checkpoint(0).unwrap().clone();
        let results = cm.restore_to(&cp).unwrap();

        assert_eq!(results.len(), 1);
        assert_eq!(results[0].1, RestoreAction::Restored);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "original");
    }

    #[test]
    fn test_restore_deletes_new_files() {
        let dir = tempfile::TempDir::new().unwrap();
        let mut cm = make_manager(&dir);

        let file = dir.path().join("new_file.txt");
        // File doesn't exist when tracked
        cm.track_file(&file).unwrap();
        cm.create_checkpoint(0).unwrap();

        // File created later
        std::fs::write(&file, "created after checkpoint").unwrap();
        assert!(file.exists());

        // Restore → should delete
        let cp = cm.find_checkpoint(0).unwrap().clone();
        let results = cm.restore_to(&cp).unwrap();

        assert_eq!(results[0].1, RestoreAction::Deleted);
        assert!(!file.exists());
    }

    #[test]
    fn test_restore_unchanged() {
        let dir = tempfile::TempDir::new().unwrap();
        let mut cm = make_manager(&dir);

        let file = dir.path().join("test.txt");
        std::fs::write(&file, "same").unwrap();
        cm.track_file(&file).unwrap();
        cm.create_checkpoint(0).unwrap();

        // File not modified → should be Unchanged
        let cp = cm.find_checkpoint(0).unwrap().clone();
        let results = cm.restore_to(&cp).unwrap();
        assert_eq!(results[0].1, RestoreAction::Unchanged);
    }

    #[test]
    fn test_truncate_after() {
        let dir = tempfile::TempDir::new().unwrap();
        let mut cm = make_manager(&dir);

        let file = dir.path().join("test.txt");
        std::fs::write(&file, "v1").unwrap();
        cm.track_file(&file).unwrap();

        cm.create_checkpoint(0).unwrap(); // seq 1
        cm.create_checkpoint(2).unwrap(); // seq 2
        cm.create_checkpoint(4).unwrap(); // seq 3

        cm.truncate_after(1);
        assert_eq!(cm.checkpoint_count(), 1);
        assert_eq!(cm.checkpoints[0].sequence, 1);
    }

    #[test]
    fn test_max_checkpoints_circular_buffer() {
        let dir = tempfile::TempDir::new().unwrap();
        let mut cm = make_manager(&dir);

        let file = dir.path().join("test.txt");
        std::fs::write(&file, "content").unwrap();
        cm.track_file(&file).unwrap();

        for i in 0..MAX_CHECKPOINTS + 10 {
            cm.create_checkpoint(i).unwrap();
        }

        assert_eq!(cm.checkpoint_count(), MAX_CHECKPOINTS);
        // Oldest should have been evicted
        assert!(cm.checkpoints[0].message_index >= 10);
    }

    #[test]
    fn test_content_hash() {
        let h1 = content_hash(b"hello");
        let h2 = content_hash(b"hello");
        let h3 = content_hash(b"world");
        assert_eq!(h1, h2);
        assert_ne!(h1, h3);
    }

    #[test]
    fn test_path_hash() {
        let h1 = path_hash(Path::new("/a/b/c.txt"));
        let h2 = path_hash(Path::new("/a/b/c.txt"));
        let h3 = path_hash(Path::new("/x/y/z.txt"));
        assert_eq!(h1, h2);
        assert_ne!(h1, h3);
        assert_eq!(h1.len(), 16);
    }

    #[test]
    fn test_full_rewind_flow() {
        let dir = tempfile::TempDir::new().unwrap();
        let mut cm = make_manager(&dir);

        let file_a = dir.path().join("a.txt");
        let file_b = dir.path().join("b.txt");

        // Initial state: a.txt exists, b.txt does not
        std::fs::write(&file_a, "original_a").unwrap();

        // Turn 0: track both
        cm.track_file(&file_a).unwrap();
        cm.track_file(&file_b).unwrap();
        cm.create_checkpoint(0).unwrap();

        // Simulate edits: modify a.txt, create b.txt
        std::fs::write(&file_a, "modified_a").unwrap();
        std::fs::write(&file_b, "new_b").unwrap();

        // Turn 1: checkpoint after edits
        cm.create_checkpoint(2).unwrap();

        // Verify current state
        assert_eq!(std::fs::read_to_string(&file_a).unwrap(), "modified_a");
        assert_eq!(std::fs::read_to_string(&file_b).unwrap(), "new_b");

        // Rewind to turn 0
        let cp = cm.find_checkpoint(0).unwrap().clone();
        let results = cm.restore_to(&cp).unwrap();
        cm.truncate_after(cp.sequence);

        // a.txt should be restored to "original_a"
        assert_eq!(std::fs::read_to_string(&file_a).unwrap(), "original_a");
        // b.txt should be deleted (didn't exist at checkpoint 0)
        assert!(!file_b.exists());

        // Check results
        let a_result = results.iter().find(|(p, _)| p == &file_a).unwrap();
        assert_eq!(a_result.1, RestoreAction::Restored);
        let b_result = results.iter().find(|(p, _)| p == &file_b).unwrap();
        assert_eq!(b_result.1, RestoreAction::Deleted);

        assert_eq!(cm.checkpoint_count(), 1);
    }
}
