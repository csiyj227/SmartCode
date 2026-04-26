//! 记忆压缩
//!
//! 检测重复和过期的记忆条目，帮助保持记忆库精简。

/// 记忆压缩器
pub struct MemoryCompactor;

impl MemoryCompactor {
    /// 查找重复或高度相似的记忆对
    ///
    /// 返回相似度超过 0.8 的记忆索引对。
    pub fn find_duplicates(entries: &[super::manager::MemoryEntry]) -> Vec<(usize, usize)> {
        let mut duplicates = Vec::new();
        for i in 0..entries.len() {
            for j in (i + 1)..entries.len() {
                let sim = Self::similarity(&entries[i].content, &entries[j].content);
                if sim >= 0.8 {
                    duplicates.push((i, j));
                }
            }
        }
        duplicates
    }

    /// 计算两个文本的相似度 (0.0-1.0)
    ///
    /// 使用 Jaccard 相似系数（基于词级别的集合交并比）。
    pub fn similarity(a: &str, b: &str) -> f64 {
        if a.is_empty() && b.is_empty() {
            return 1.0;
        }
        if a.is_empty() || b.is_empty() {
            return 0.0;
        }

        let set_a: std::collections::HashSet<&str> = a.split_whitespace().collect();
        let set_b: std::collections::HashSet<&str> = b.split_whitespace().collect();

        let intersection = set_a.intersection(&set_b).count();
        let union = set_a.union(&set_b).count();

        if union == 0 {
            0.0
        } else {
            intersection as f64 / union as f64
        }
    }

    /// 查找过期的记忆条目
    ///
    /// 返回超过 `max_age_days` 天的记忆索引列表。
    pub fn find_stale(
        entries: &[super::manager::MemoryEntry],
        max_age_days: u32,
    ) -> Vec<usize> {
        let now = chrono::Utc::now();
        let max_age = chrono::Duration::days(max_age_days as i64);

        entries
            .iter()
            .enumerate()
            .filter_map(|(i, entry)| {
                if let Ok(created) =
                    chrono::DateTime::parse_from_rfc3339(&entry.created_at)
                {
                    let age = now.signed_duration_since(created);
                    if age > max_age {
                        return Some(i);
                    }
                }
                None
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::session_memory::manager::{MemoryEntry, MemoryType};

    fn make_entry(id: &str, content: &str, created_at: &str) -> MemoryEntry {
        MemoryEntry {
            id: id.to_string(),
            name: format!("entry_{}", id),
            content: content.to_string(),
            memory_type: MemoryType::User,
            created_at: created_at.to_string(),
            relevance_score: 0.5,
        }
    }

    #[test]
    fn test_similarity_identical() {
        let sim = MemoryCompactor::similarity("hello world foo", "hello world foo");
        assert!((sim - 1.0).abs() < f64::EPSILON);
    }

    #[test]
    fn test_similarity_completely_different() {
        let sim = MemoryCompactor::similarity("hello world", "foo bar baz");
        assert!((sim - 0.0).abs() < f64::EPSILON);
    }

    #[test]
    fn test_similarity_partial_overlap() {
        let sim = MemoryCompactor::similarity("hello world foo", "hello world bar");
        // 交集: {hello, world} = 2, 并集: {hello, world, foo, bar} = 4
        assert!((sim - 0.5).abs() < f64::EPSILON);
    }

    #[test]
    fn test_similarity_empty() {
        assert!((MemoryCompactor::similarity("", "") - 1.0).abs() < f64::EPSILON);
        assert!((MemoryCompactor::similarity("hello", "") - 0.0).abs() < f64::EPSILON);
        assert!((MemoryCompactor::similarity("", "hello") - 0.0).abs() < f64::EPSILON);
    }

    #[test]
    fn test_find_duplicates() {
        let entries = vec![
            make_entry("1", "use tokio for async runtime in rust", "2025-01-01T00:00:00Z"),
            make_entry("2", "use tokio for async runtime in rust projects", "2025-01-02T00:00:00Z"),
            make_entry("3", "python virtualenv setup guide", "2025-01-03T00:00:00Z"),
        ];
        let dups = MemoryCompactor::find_duplicates(&entries);
        // 条目 1 和 2 高度相似
        assert!(!dups.is_empty());
        assert!(dups.contains(&(0, 1)));
    }

    #[test]
    fn test_find_duplicates_no_duplicates() {
        let entries = vec![
            make_entry("1", "rust async programming", "2025-01-01T00:00:00Z"),
            make_entry("2", "python web development", "2025-01-02T00:00:00Z"),
            make_entry("3", "docker container setup", "2025-01-03T00:00:00Z"),
        ];
        let dups = MemoryCompactor::find_duplicates(&entries);
        assert!(dups.is_empty());
    }

    #[test]
    fn test_find_stale() {
        let entries = vec![
            make_entry("1", "recent", "2025-01-01T00:00:00Z"),
            make_entry("2", "old", "2020-01-01T00:00:00Z"),
            make_entry("3", "very old", "2019-01-01T00:00:00Z"),
        ];
        let stale = MemoryCompactor::find_stale(&entries, 365);
        // 2020 和 2019 的条目应该超过 365 天
        assert!(stale.contains(&1));
        assert!(stale.contains(&2));
    }

    #[test]
    fn test_find_stale_none() {
        let now = chrono::Utc::now().to_rfc3339();
        let entries = vec![
            make_entry("1", "fresh", &now),
            make_entry("2", "also fresh", &now),
        ];
        let stale = MemoryCompactor::find_stale(&entries, 365);
        assert!(stale.is_empty());
    }
}
