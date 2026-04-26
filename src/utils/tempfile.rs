/// Temp file management with automatic cleanup on drop.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// Manages temporary files and directories, cleaning them up when dropped.
#[derive(Debug, Clone)]
pub struct TempFileManager {
    entries: Arc<Mutex<Vec<TempEntry>>>,
    base_dir: PathBuf,
}

#[derive(Debug)]
enum TempEntry {
    File(PathBuf),
    Dir(PathBuf),
}

impl TempFileManager {
    /// Create a new manager that stores temp files under `base_dir`.
    pub fn new(base_dir: impl AsRef<Path>) -> io::Result<Self> {
        let base_dir = base_dir.as_ref().to_path_buf();
        fs::create_dir_all(&base_dir)?;
        Ok(Self {
            entries: Arc::new(Mutex::new(Vec::new())),
            base_dir,
        })
    }

    /// Create a new manager using the system temp directory.
    pub fn with_system_temp() -> io::Result<Self> {
        let base = std::env::temp_dir().join("smartcode-temp");
        Self::new(base)
    }

    /// Create a temp file with the given name and contents. Returns the path.
    pub fn create_temp_file(&self, name: &str, contents: &[u8]) -> io::Result<PathBuf> {
        let path = self.base_dir.join(name);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&path, contents)?;
        self.entries.lock().unwrap().push(TempEntry::File(path.clone()));
        Ok(path)
    }

    /// Create a uniquely-named temp file with a given prefix and extension.
    pub fn create_unique_file(&self, prefix: &str, ext: &str, contents: &[u8]) -> io::Result<PathBuf> {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let name = format!("{}-{}.{}", prefix, stamp, ext);
        self.create_temp_file(&name, contents)
    }

    /// Create a temp directory with the given name. Returns the path.
    pub fn create_temp_dir(&self, name: &str) -> io::Result<PathBuf> {
        let path = self.base_dir.join(name);
        fs::create_dir_all(&path)?;
        self.entries.lock().unwrap().push(TempEntry::Dir(path.clone()));
        Ok(path)
    }

    /// Remove all tracked temp files and directories.
    pub fn cleanup_all(&self) -> io::Result<()> {
        let mut entries = self.entries.lock().unwrap();
        for entry in entries.drain(..).rev() {
            match entry {
                TempEntry::File(p) => { let _ = fs::remove_file(&p); }
                TempEntry::Dir(p) => { let _ = fs::remove_dir_all(&p); }
            }
        }
        Ok(())
    }

    /// Number of tracked entries.
    pub fn count(&self) -> usize {
        self.entries.lock().unwrap().len()
    }

    /// The base directory where temp files are stored.
    pub fn base_dir(&self) -> &Path {
        &self.base_dir
    }
}

impl Drop for TempFileManager {
    fn drop(&mut self) {
        let _ = self.cleanup_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_dir() -> PathBuf {
        std::env::temp_dir().join(format!("smartcode-test-{}", std::process::id()))
    }

    #[test]
    fn test_create_temp_file() {
        let dir = test_dir().join("t1");
        let mgr = TempFileManager::new(&dir).unwrap();
        let path = mgr.create_temp_file("hello.txt", b"world").unwrap();
        assert!(path.exists());
        assert_eq!(fs::read_to_string(&path).unwrap(), "world");
        drop(mgr);
        assert!(!path.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_create_temp_dir() {
        let dir = test_dir().join("t2");
        let mgr = TempFileManager::new(&dir).unwrap();
        let d = mgr.create_temp_dir("subdir").unwrap();
        assert!(d.is_dir());
        drop(mgr);
        assert!(!d.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_cleanup_all() {
        let dir = test_dir().join("t3");
        let mgr = TempFileManager::new(&dir).unwrap();
        mgr.create_temp_file("a.txt", b"a").unwrap();
        mgr.create_temp_file("b.txt", b"b").unwrap();
        assert_eq!(mgr.count(), 2);
        mgr.cleanup_all().unwrap();
        assert_eq!(mgr.count(), 0);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_create_unique_file() {
        let dir = test_dir().join("t4");
        let mgr = TempFileManager::new(&dir).unwrap();
        let p1 = mgr.create_unique_file("test", "txt", b"data1").unwrap();
        let p2 = mgr.create_unique_file("test", "txt", b"data2").unwrap();
        assert_ne!(p1, p2);
        assert!(p1.exists());
        assert!(p2.exists());
        drop(mgr);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_count() {
        let dir = test_dir().join("t5");
        let mgr = TempFileManager::new(&dir).unwrap();
        assert_eq!(mgr.count(), 0);
        mgr.create_temp_file("f.txt", b"x").unwrap();
        assert_eq!(mgr.count(), 1);
        mgr.create_temp_dir("d").unwrap();
        assert_eq!(mgr.count(), 2);
        drop(mgr);
        let _ = fs::remove_dir_all(&dir);
    }
}
