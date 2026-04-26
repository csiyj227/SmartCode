//! LSP Diagnostic Registry
//!
//! A higher-level registry that collects, queries, and summarizes diagnostics
//! by file, severity, and source. Complements the lower-level `DiagnosticsStore`
//! in the LSP client.

/// Severity level for a diagnostic entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DiagnosticSeverity {
    Error,
    Warning,
    Info,
    Hint,
}

impl DiagnosticSeverity {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warning => "warning",
            Self::Info => "info",
            Self::Hint => "hint",
        }
    }
}

/// A single diagnostic entry in the registry.
#[derive(Debug, Clone)]
pub struct DiagnosticEntry {
    pub file: String,
    pub line: usize,
    pub col: usize,
    pub severity: DiagnosticSeverity,
    pub message: String,
    pub source: String,
}

/// Counts of diagnostics grouped by severity.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DiagnosticSummary {
    pub errors: usize,
    pub warnings: usize,
    pub infos: usize,
    pub hints: usize,
}

impl DiagnosticSummary {
    /// Total number of diagnostics across all severities.
    pub fn total(&self) -> usize {
        self.errors + self.warnings + self.infos + self.hints
    }
}

/// Registry that collects and queries diagnostic entries.
pub struct DiagnosticRegistry {
    entries: Vec<DiagnosticEntry>,
}

impl DiagnosticRegistry {
    /// Create an empty registry.
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
        }
    }

    /// Add a diagnostic entry to the registry.
    pub fn add(&mut self, entry: DiagnosticEntry) {
        self.entries.push(entry);
    }

    /// Return all entries for a given file path.
    pub fn by_file(&self, file: &str) -> Vec<&DiagnosticEntry> {
        self.entries.iter().filter(|e| e.file == file).collect()
    }

    /// Return all entries with the given severity.
    pub fn by_severity(&self, severity: DiagnosticSeverity) -> Vec<&DiagnosticEntry> {
        self.entries.iter().filter(|e| e.severity == severity).collect()
    }

    /// Return all entries from a given source (e.g., "rustc", "clippy").
    pub fn by_source(&self, source: &str) -> Vec<&DiagnosticEntry> {
        self.entries.iter().filter(|e| e.source == source).collect()
    }

    /// Clear all entries.
    pub fn clear(&mut self) {
        self.entries.clear();
    }

    /// Clear entries for a specific file.
    pub fn clear_file(&mut self, file: &str) {
        self.entries.retain(|e| e.file != file);
    }

    /// Total number of entries.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the registry is empty.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Produce a summary with counts by severity.
    pub fn summary(&self) -> DiagnosticSummary {
        let mut s = DiagnosticSummary::default();
        for entry in &self.entries {
            match entry.severity {
                DiagnosticSeverity::Error => s.errors += 1,
                DiagnosticSeverity::Warning => s.warnings += 1,
                DiagnosticSeverity::Info => s.infos += 1,
                DiagnosticSeverity::Hint => s.hints += 1,
            }
        }
        s
    }

    /// Return all entries (read-only).
    pub fn all(&self) -> &[DiagnosticEntry] {
        &self.entries
    }
}

impl Default for DiagnosticRegistry {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_entry(file: &str, severity: DiagnosticSeverity, source: &str) -> DiagnosticEntry {
        DiagnosticEntry {
            file: file.to_string(),
            line: 1,
            col: 0,
            severity,
            message: format!("{} in {}", severity.label(), file),
            source: source.to_string(),
        }
    }

    #[test]
    fn test_new_registry_is_empty() {
        let reg = DiagnosticRegistry::new();
        assert!(reg.is_empty());
        assert_eq!(reg.len(), 0);
    }

    #[test]
    fn test_add_and_len() {
        let mut reg = DiagnosticRegistry::new();
        reg.add(make_entry("a.rs", DiagnosticSeverity::Error, "rustc"));
        reg.add(make_entry("b.rs", DiagnosticSeverity::Warning, "clippy"));
        assert_eq!(reg.len(), 2);
        assert!(!reg.is_empty());
    }

    #[test]
    fn test_by_file() {
        let mut reg = DiagnosticRegistry::new();
        reg.add(make_entry("a.rs", DiagnosticSeverity::Error, "rustc"));
        reg.add(make_entry("b.rs", DiagnosticSeverity::Error, "rustc"));
        reg.add(make_entry("a.rs", DiagnosticSeverity::Warning, "clippy"));

        assert_eq!(reg.by_file("a.rs").len(), 2);
        assert_eq!(reg.by_file("b.rs").len(), 1);
        assert_eq!(reg.by_file("c.rs").len(), 0);
    }

    #[test]
    fn test_by_severity() {
        let mut reg = DiagnosticRegistry::new();
        reg.add(make_entry("a.rs", DiagnosticSeverity::Error, "rustc"));
        reg.add(make_entry("a.rs", DiagnosticSeverity::Error, "rustc"));
        reg.add(make_entry("a.rs", DiagnosticSeverity::Warning, "clippy"));
        reg.add(make_entry("a.rs", DiagnosticSeverity::Hint, "clippy"));

        assert_eq!(reg.by_severity(DiagnosticSeverity::Error).len(), 2);
        assert_eq!(reg.by_severity(DiagnosticSeverity::Warning).len(), 1);
        assert_eq!(reg.by_severity(DiagnosticSeverity::Hint).len(), 1);
        assert_eq!(reg.by_severity(DiagnosticSeverity::Info).len(), 0);
    }

    #[test]
    fn test_by_source() {
        let mut reg = DiagnosticRegistry::new();
        reg.add(make_entry("a.rs", DiagnosticSeverity::Error, "rustc"));
        reg.add(make_entry("a.rs", DiagnosticSeverity::Warning, "clippy"));
        reg.add(make_entry("b.rs", DiagnosticSeverity::Warning, "clippy"));

        assert_eq!(reg.by_source("rustc").len(), 1);
        assert_eq!(reg.by_source("clippy").len(), 2);
        assert_eq!(reg.by_source("unknown").len(), 0);
    }

    #[test]
    fn test_clear() {
        let mut reg = DiagnosticRegistry::new();
        reg.add(make_entry("a.rs", DiagnosticSeverity::Error, "rustc"));
        reg.add(make_entry("b.rs", DiagnosticSeverity::Warning, "clippy"));
        assert_eq!(reg.len(), 2);

        reg.clear();
        assert!(reg.is_empty());
    }

    #[test]
    fn test_clear_file() {
        let mut reg = DiagnosticRegistry::new();
        reg.add(make_entry("a.rs", DiagnosticSeverity::Error, "rustc"));
        reg.add(make_entry("b.rs", DiagnosticSeverity::Warning, "clippy"));
        reg.add(make_entry("a.rs", DiagnosticSeverity::Hint, "clippy"));

        reg.clear_file("a.rs");
        assert_eq!(reg.len(), 1);
        assert_eq!(reg.by_file("a.rs").len(), 0);
        assert_eq!(reg.by_file("b.rs").len(), 1);
    }

    #[test]
    fn test_summary() {
        let mut reg = DiagnosticRegistry::new();
        reg.add(make_entry("a.rs", DiagnosticSeverity::Error, "rustc"));
        reg.add(make_entry("a.rs", DiagnosticSeverity::Error, "rustc"));
        reg.add(make_entry("b.rs", DiagnosticSeverity::Warning, "clippy"));
        reg.add(make_entry("c.rs", DiagnosticSeverity::Info, "analyzer"));
        reg.add(make_entry("c.rs", DiagnosticSeverity::Hint, "clippy"));
        reg.add(make_entry("d.rs", DiagnosticSeverity::Hint, "clippy"));

        let s = reg.summary();
        assert_eq!(s.errors, 2);
        assert_eq!(s.warnings, 1);
        assert_eq!(s.infos, 1);
        assert_eq!(s.hints, 2);
        assert_eq!(s.total(), 6);
    }

    #[test]
    fn test_summary_empty() {
        let reg = DiagnosticRegistry::new();
        let s = reg.summary();
        assert_eq!(s.total(), 0);
        assert_eq!(s, DiagnosticSummary::default());
    }

    #[test]
    fn test_all_entries() {
        let mut reg = DiagnosticRegistry::new();
        reg.add(make_entry("a.rs", DiagnosticSeverity::Error, "rustc"));
        assert_eq!(reg.all().len(), 1);
        assert_eq!(reg.all()[0].file, "a.rs");
    }

    #[test]
    fn test_default_trait() {
        let reg = DiagnosticRegistry::default();
        assert!(reg.is_empty());
    }

    #[test]
    fn test_severity_label() {
        assert_eq!(DiagnosticSeverity::Error.label(), "error");
        assert_eq!(DiagnosticSeverity::Warning.label(), "warning");
        assert_eq!(DiagnosticSeverity::Info.label(), "info");
        assert_eq!(DiagnosticSeverity::Hint.label(), "hint");
    }
}
