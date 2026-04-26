/// Tracks the age and access patterns of a memory entry.
#[derive(Debug, Clone)]
pub struct MemoryAge {
    /// Unix timestamp when the entry was created.
    pub created_at: u64,
    /// Unix timestamp when the entry was last accessed.
    pub last_accessed: u64,
    /// Number of times the entry has been accessed.
    pub access_count: u32,
    /// Decay rate for relevance (0.0 = no decay, 1.0 = instant decay).
    /// Typical values: 0.01 - 0.1.
    pub relevance_decay: f64,
}

/// Seconds in a day.
const SECS_PER_DAY: u64 = 86400;

/// Calculate the age of an entry in days from its creation timestamp.
///
/// Uses the current system time. Returns 0 if created_at is in the future.
pub fn age_days(created_at: u64) -> u64 {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    now.saturating_sub(created_at) / SECS_PER_DAY
}

/// Compute a relevance score for a memory entry.
///
/// The score decays exponentially with age in days, but is boosted
/// by access count.  Formula:
///
/// ```text
/// base = exp(-decay * age_days)
/// boost = log2(1 + access_count)
/// score = clamp(base * (1 + 0.1 * boost), 0, 1)
/// ```
pub fn relevance_score(age: &MemoryAge) -> f64 {
    let days = age_days(age.created_at) as f64;
    let base = (-age.relevance_decay * days).exp();
    let boost = (1.0 + age.access_count as f64).log2();
    let score = base * (1.0 + 0.1 * boost);
    score.clamp(0.0, 1.0)
}

/// Determine whether a memory entry should be expired.
///
/// An entry expires if its age exceeds `max_age_days` AND its access
/// count is below 3 (frequently accessed entries are preserved).
pub fn should_expire(age: &MemoryAge, max_age_days: u64) -> bool {
    let days = age_days(age.created_at);
    days > max_age_days && age.access_count < 3
}

/// Update the access metadata for a memory entry.
///
/// Sets `last_accessed` to the current time and increments `access_count`.
pub fn update_access(age: &mut MemoryAge) {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    age.last_accessed = now;
    age.access_count = age.access_count.saturating_add(1);
}

/// Sort a slice of `(id, MemoryAge)` pairs by relevance score descending.
pub fn sort_by_relevance(entries: &mut [(String, MemoryAge)]) {
    entries.sort_by(|a, b| {
        let score_a = relevance_score(&a.1);
        let score_b = relevance_score(&b.1);
        score_b
            .partial_cmp(&score_a)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
}

/// Remove all expired entries from the list and return how many were removed.
pub fn cleanup_expired(entries: &mut Vec<(String, MemoryAge)>, max_age_days: u64) -> usize {
    let before = entries.len();
    entries.retain(|(_, age)| !should_expire(age, max_age_days));
    before - entries.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now_secs() -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs()
    }

    fn make_age(days_old: u64, access_count: u32, decay: f64) -> MemoryAge {
        let now = now_secs();
        MemoryAge {
            created_at: now.saturating_sub(days_old * SECS_PER_DAY),
            last_accessed: now,
            access_count,
            relevance_decay: decay,
        }
    }

    #[test]
    fn test_age_days_recent() {
        let now = now_secs();
        assert_eq!(age_days(now), 0);
    }

    #[test]
    fn test_age_days_old() {
        let now = now_secs();
        let ten_days_ago = now - 10 * SECS_PER_DAY;
        assert_eq!(age_days(ten_days_ago), 10);
    }

    #[test]
    fn test_relevance_score_new_entry() {
        let age = make_age(0, 0, 0.05);
        let score = relevance_score(&age);
        // Brand new entry should have high relevance
        assert!(score > 0.9, "score was {}", score);
    }

    #[test]
    fn test_relevance_score_old_entry_decays() {
        let new_age = make_age(0, 0, 0.05);
        let old_age = make_age(60, 0, 0.05);
        let new_score = relevance_score(&new_age);
        let old_score = relevance_score(&old_age);
        assert!(new_score > old_score, "new={} old={}", new_score, old_score);
    }

    #[test]
    fn test_relevance_score_access_boost() {
        let low = make_age(30, 0, 0.05);
        let high = make_age(30, 10, 0.05);
        assert!(
            relevance_score(&high) > relevance_score(&low),
            "high_access={} low_access={}",
            relevance_score(&high),
            relevance_score(&low)
        );
    }

    #[test]
    fn test_should_expire_old_unused() {
        let age = make_age(100, 0, 0.05);
        assert!(should_expire(&age, 90));
    }

    #[test]
    fn test_should_not_expire_frequently_accessed() {
        let age = make_age(100, 5, 0.05);
        assert!(!should_expire(&age, 90));
    }

    #[test]
    fn test_update_access() {
        let mut age = make_age(5, 2, 0.05);
        let old_count = age.access_count;
        update_access(&mut age);
        assert_eq!(age.access_count, old_count + 1);
        assert!(age.last_accessed >= now_secs() - 1);
    }

    #[test]
    fn test_sort_by_relevance() {
        let mut entries = vec![
            ("old".into(), make_age(100, 0, 0.05)),
            ("new".into(), make_age(0, 0, 0.05)),
            ("mid".into(), make_age(30, 0, 0.05)),
        ];
        sort_by_relevance(&mut entries);
        assert_eq!(entries[0].0, "new");
        assert_eq!(entries[2].0, "old");
    }

    #[test]
    fn test_cleanup_expired() {
        let mut entries = vec![
            ("keep".into(), make_age(10, 0, 0.05)),
            ("expire".into(), make_age(100, 0, 0.05)),
            ("keep2".into(), make_age(5, 0, 0.05)),
        ];
        let removed = cleanup_expired(&mut entries, 50);
        assert_eq!(removed, 1);
        assert_eq!(entries.len(), 2);
        assert!(entries.iter().all(|(id, _)| id != "expire"));
    }
}
